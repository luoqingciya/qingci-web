import { SOLVED, validateCube, verifiedSolution } from './logic'

/** 按需求解。每次结束都释放 Worker 的剪枝表，取消时也立即中断 CPU 计算。 */
export async function solveOptions(state: string, signal?: AbortSignal): Promise<string[][]> {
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
  return new Promise<string[][]>((resolve, reject) => {
    let best: string[][] = []
    abort = () => reject(signal?.reason ?? new DOMException('已取消', 'AbortError'))
    timeout = setTimeout(() => reject(new Error('求解超时，请重试。')), 30000)
    signal?.addEventListener('abort', abort, { once: true })
    worker.onerror = () => reject(new Error('求解器加载失败，请刷新页面重试。'))
    worker.onmessage = ({ data }: MessageEvent<{ paths: string[][]; pending?: boolean } | null>) => {
      const paths = data?.paths
      // 每套都按独立贴纸模型重放。后续更深搜索失败时仍保留已核验的结果。
      if (!Array.isArray(paths) || !paths.length || paths.length > 3 ||
          !paths.every(path => verifiedSolution(state, path))) {
        if (best.length) resolve(best)
        else reject(new Error('未能验证复原步骤，请检查输入后重试。'))
        return
      }
      // 单次两阶段搜索不可中断。收到首个可用解后另设硬上限，超时直接释放 Worker。
      if (!best.length && data?.pending) {
        clearTimeout(timeout)
        timeout = setTimeout(() => resolve(best), 500)
      }
      best = paths
      if (!data?.pending) resolve(best)
    }
    worker.onmessageerror = () => reject(new Error('无法读取复原步骤，请重试。'))
    worker.postMessage(state)
  }).finally(() => {
    clearTimeout(timeout)
    signal?.removeEventListener('abort', abort)
    worker.terminate()
  })
}

export async function solveCube(state: string, signal?: AbortSignal): Promise<string[]> {
  return (await solveOptions(state, signal))[0] ?? []
}
