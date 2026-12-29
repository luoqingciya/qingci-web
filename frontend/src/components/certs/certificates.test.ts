import { describe, expect, it } from 'vitest'
import type { DnsProviderMeta, SslCertificate, SslOverview } from '../../api/ssl'
import { certificateDraft, dnsCredentials, filterCertificates, planCertificateSave, splitEntries } from './certificates'
import { readPem, suggestedPemName } from './pem'

const overview = { dns_accounts: [{ id: 11 }], acme_accounts: [{ id: 22 }] } as SslOverview
const manual = {
  id: 1, name: 'demo', source: 'manual',
  primary_domain: 'EXAMPLE.com', domains: ['*.example.com', 'example.com'],
  key_type: 'rsa', auto_deploy: false, trigger_reload: false, auto_renew: false,
  deploy_subdir: ' existing ',
} as SslCertificate
const acme = {
  ...manual, id: 2, name: 'API', source: 'acme', key_type: 'ec384',
  domains: ['api.example.net'], dns_account_id: 7, acme_account_id: 8,
}

describe('证书管理', () => {
  it('筛选兼容主域名单独存储、通配符且与关键字取交集', () => {
    expect(filterCertificates([manual, acme], 'www.example.com', ' DEMO ')).toEqual([manual])
    expect(filterCertificates([manual], 'a.b.example.com', '')).toEqual([])
    expect(filterCertificates([acme], '*.example.net', 'example.com')).toEqual([acme])
    expect(filterCertificates([manual, acme], 'www.example.com', 'api')).toEqual([])
  })

  it('新建使用首个账户，按顺序保留域名且默认不签发', () => {
    const draft = certificateDraft(overview)
    draft.name = '  demo  '
    draft.domainsText = 'example.com ; \n *.example.com,, '
    expect(planCertificateSave(draft, undefined, false)).toEqual({
      kind: 'create',
      payload: {
        name: 'demo', domains: ['example.com', '*.example.com'], key_type: 'ec256',
        dns_account_id: 11, acme_account_id: 22, auto_deploy: true, trigger_reload: true,
        auto_renew: true, renew_before_days: 30, issue_immediately: false,
      },
    })
  })

  it('编辑手动证书不得意外绑定 ACME 账户', () => {
    const draft = certificateDraft(overview, manual)
    expect(draft.domainsText).toBe('example.com\n*.example.com')
    const result = planCertificateSave(draft, manual, false)
    expect(result).toEqual({
      kind: 'update', id: 1,
      payload: { name: 'demo', deploy_subdir: 'existing', auto_deploy: false, trigger_reload: false },
    })
  })

  it('转换为 ACME 先更新托管设置，签发单独触发', () => {
    const draft = certificateDraft(overview, manual, true)
    draft.issue_immediately = true
    const result = planCertificateSave(draft, manual, true)
    expect(result).toMatchObject({
      kind: 'convert', id: 1, issue: true,
      payload: { source: 'acme', auto_renew: true, key_type: 'ec256', domains: ['example.com', '*.example.com'] },
    })
    expect(result.payload).not.toHaveProperty('issue_immediately')
  })

  it('编辑现有 ACME 保留密钥算法和账户，空域名不清空旧值', () => {
    const draft = certificateDraft(overview, acme)
    draft.domainsText = ''
    const { payload } = planCertificateSave(draft, acme, false)
    expect(payload).toMatchObject({ key_type: 'ec384', dns_account_id: 7, acme_account_id: 8 })
    expect(JSON.parse(JSON.stringify(payload))).not.toHaveProperty('domains')
  })

  it('创建与转换前校验账户和域名', () => {
    const draft = certificateDraft(null)
    expect(() => planCertificateSave(draft, undefined, false)).toThrow('名称')
    draft.name = 'demo'
    expect(() => planCertificateSave(draft, manual, true)).toThrow('域名')
    draft.domainsText = 'example.com'
    expect(() => planCertificateSave(draft, undefined, false)).toThrow('账户')
    expect(() => planCertificateSave(draft, manual, true)).toThrow('账户')
  })

  it('DNS 凭据按服务商恢复公开字段且永不回填密文或脱敏值', () => {
    const meta = {
      code: 'huawei',
      fields: [{ key: 'region', default: 'cn' }, { key: 'token', secret: true, default: 'masked' }],
    } as DnsProviderMeta
    const account = { provider: 'huawei', public_fields: { region: 'us', token: '***' } } as const
    expect(dnsCredentials(meta, account)).toEqual({ region: 'us', token: '' })
    expect(dnsCredentials({ ...meta, code: 'dnspod' }, account)).toEqual({ region: 'cn', token: '' })
    expect(dnsCredentials(undefined, account)).toEqual({})
  })

  it('Nginx 黑名单分隔符不影响 IPv6 和 CIDR', () => {
    expect(splitEntries('::1;\n203.0.113.0/24, 2001:db8::1')).toEqual(['::1', '203.0.113.0/24', '2001:db8::1'])
  })
})

describe('PEM 文件导入', () => {
  const block = (kind: string, body: string) => ['-----BEGIN ' + kind + '-----', body, '-----END ' + kind + '-----'].join('\n')
  const chain = [block('CERTIFICATE', 'leaf'), block('CERTIFICATE', 'issuer')].join('\n')
  const key = block('EC PRIVATE KEY', 'sample')
  const combined = new File(['header\n', chain, '\n', key], 'example.com.pem')

  it('混合文件按顺序分开证书链与私钥，指定导入时不混入另一部分', async () => {
    expect(await readPem(combined, 'auto')).toEqual({ fullchain: chain, privkey: key })
    expect(await readPem(combined, 'fullchain')).toStrictEqual({ fullchain: chain, privkey: undefined })
    expect(await readPem(combined, 'privkey')).toStrictEqual({ fullchain: undefined, privkey: key })
  })

  it('拒绝二进制、超限或目标格式不符的文件', async () => {
    await expect(readPem(new File(['\0'], 'bin'), 'auto')).rejects.toThrow('二进制')
    await expect(readPem(new File(['a'.repeat(262145)], 'large'), 'auto')).rejects.toThrow('256 KB')
    await expect(readPem(new File([key], 'wrong'), 'fullchain')).rejects.toThrow('CERTIFICATE')
    await expect(readPem(new File([chain], 'wrong'), 'privkey')).rejects.toThrow('私钥')
  })

  it('通用文件名不抢占证书名称', () => {
    expect(suggestedPemName('FullChain.pem')).toBe('')
    expect(suggestedPemName('example.com.CRT')).toBe('example.com')
  })
})
