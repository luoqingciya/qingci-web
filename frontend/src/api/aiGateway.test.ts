import { describe, expect, it } from 'vitest'
import { payload, readEvents } from './aiGateway'

function events(input: string) {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (const byte of new TextEncoder().encode(input)) controller.enqueue(Uint8Array.of(byte))
      controller.close()
    },
  })
}
describe('AI 网关客户端', () => {
  it('跨 UTF-8 字节边界读取 SSE，跳过心跳，保留推理和用量', async () => {
    const input = ': keep-alive\r\n\r\ndata: {"choices":[{"delta":{"reasoning_content":"思"}}]}\r\n\r\n' +
      'data: {"choices":[{"delta":{"content":"回答"}}]}\n\ndata: {"usage":{"total_tokens":7}}\n\ndata: [DONE]\n\n'
    const items: object[] = []
    await readEvents(events(input), d => items.push(d))
    expect(items).toEqual([{ reasoning_content: '思' }, { content: '回答' }, { tokens: 7 }])
  })
  it('显示上游错误，提前断开也不会当作成功', async () => {
    await expect(readEvents(events('data: {"error":{"message":"模型不可用"}}\n\n'), () => {})).rejects.toThrow('模型不可用')
    await expect(readEvents(events(': heartbeat\n\n'), () => {})).rejects.toThrow('连接中断')
  })
  it('转换多模态输入，历史回答不重复发送推理过程', () => {
    const body = JSON.parse(payload('demo', [
      { role: 'assistant', content: 'answer', thought: 'private' },
      { role: 'user', content: '问题', files: [
        { name: 'a', mime: 'image/png', url: 'data:image/png;base64,YQ==' },
        { name: 'b', mime: 'application/pdf', url: 'data:application/pdf;base64,YQ==' },
        { name: 'c', mime: 'audio/wav', url: 'data:audio/wav;base64,YQ==' },
      ] },
    ]))
    expect(body.messages[0]).toEqual({ role: 'assistant', content: 'answer' })
    expect(body.messages[1].content.map((p: {type: string}) => p.type)).toEqual(['text', 'image_url', 'file', 'input_audio'])
    expect(body.messages[1].content[3].input_audio.data).toBe('YQ==')
  })
})
