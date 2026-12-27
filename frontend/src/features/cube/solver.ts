import { applyMove, SOLVED, validateCube } from './logic'

/** 按需求解。每次结束都释放 Worker 的剪枝表，取消时也立即中断 CPU 计算。 */
export async function solveCube(state: string, signal?: AbortSignal): Promise<string[]> {
  signal?.throwIfAborted()
  const problem = validateCube(state)
  if (problem) throw new Error(problem)
  if (state === SOLVED) return []

  let worker: Worker
  try {
    worker = new Worker(new URL('./solver.worker.ts', import.meta.url), { type: 'module' })
  } catch {
    throw new Error('浏览器无法启动求解器，请检查浏览器设置后重试。')
  }

  let timeout: ReturnType<typeof setTimeout>
  let abort: () => void
  return new Promise<string[]>((resolve, reject) => {
    abort = () => reject(signal?.reason ?? new DOMException('已取消', 'AbortError'))
    timeout = setTimeout(() => reject(new Error('求解超时，请重试。')), 30000)
    signal?.addEventListener('abort', abort, { once: true })
    worker.onerror = () => reject(new Error('求解器加载失败，请刷新页面重试。'))
    worker.onmessage = ({ data }: MessageEvent<string[] | null>) => {
      // 独立按贴纸顺序重放一次，只有六面确实还原才向用户展示结果。
      if (data?.length && data.every(move => /^[URFDLB]['2]?$/.test(move)) && data.reduce(applyMove, state) === SOLVED) {
        resolve(data)
      } else {
        reject(new Error('未能验证复原步骤，请检查输入后重试。'))
      }
    }
    worker.onmessageerror = () => reject(new Error('无法读取复原步骤，请重试。'))
    worker.postMessage(state)
  }).finally(() => {
    clearTimeout(timeout)
    signal?.removeEventListener('abort', abort)
    worker.terminate()
  })
}
