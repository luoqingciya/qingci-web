import { describe, expect, it } from 'vitest'

import { b64urlToBuffer, bufferToB64url } from './base64url'

/** 构造 ArrayBuffer。 */
function buf(bytes: number[]): ArrayBuffer {
  return new Uint8Array(bytes).buffer
}

/** 读取 ArrayBuffer 的字节。 */
function bytesOf(buffer: ArrayBuffer): number[] {
  return Array.from(new Uint8Array(buffer))
}

describe('b64urlToBuffer', () => {
  it('解码不含填充的 base64url', () => {
    // "hello" -> aGVsbG8
    expect(bytesOf(b64urlToBuffer('aGVsbG8'))).toEqual([104, 101, 108, 108, 111])
  })

  it('解码使用 - 与 _ 的 base64url', () => {
    // 0xfb 0xff 0xbf 在 base64 中是 "+/+/"，base64url 里应写成 "-_-_"
    expect(bytesOf(b64urlToBuffer('-_-_'))).toEqual([251, 255, 191])
  })

  it('解码需要补齐填充的输入', () => {
    // 长度 2 的 base64url 需要补 2 个 '='
    expect(bytesOf(b64urlToBuffer('AA'))).toEqual([0])
    expect(bytesOf(b64urlToBuffer('AAA'))).toEqual([0, 0])
  })

  it('解码空字符串', () => {
    expect(bytesOf(b64urlToBuffer(''))).toEqual([])
  })
})

describe('bufferToB64url', () => {
  it('编码为无填充的 base64url', () => {
    expect(bufferToB64url(buf([104, 101, 108, 108, 111]))).toBe('aGVsbG8')
  })

  it('把 + 与 / 转成 - 与 _', () => {
    expect(bufferToB64url(buf([251, 255, 191]))).toBe('-_-_')
  })

  it('不输出尾部填充', () => {
    expect(bufferToB64url(buf([0]))).toBe('AA')
    expect(bufferToB64url(buf([0, 0]))).toBe('AAA')
  })

  it('null / undefined 返回空字符串', () => {
    expect(bufferToB64url(null)).toBe('')
    expect(bufferToB64url(undefined)).toBe('')
  })
})

describe('往返一致性', () => {
  it('256 种字节值都能原样往返', () => {
    const all = Array.from({ length: 256 }, (_, index) => index)
    const encoded = bufferToB64url(buf(all))
    expect(bytesOf(b64urlToBuffer(encoded))).toEqual(all)
  })

  it('随机字节串往返一致', () => {
    for (let round = 0; round < 20; round += 1) {
      const length = 1 + Math.floor(Math.random() * 64)
      const source = Array.from({ length }, () =>
        Math.floor(Math.random() * 256),
      )
      const encoded = bufferToB64url(buf(source))
      // base64url 不应出现 + / =
      expect(encoded).not.toMatch(/[+/=]/)
      expect(bytesOf(b64urlToBuffer(encoded))).toEqual(source)
    }
  })
})
