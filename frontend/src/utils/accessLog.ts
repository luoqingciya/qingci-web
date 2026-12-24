export function parseAccess(line: string) {
  const match = /^(\S+) .*?\[([^\]]+)\] "(\S+) (.*?) HTTP\/[\d.]+" (\d{3}) /.exec(line)
  if (!match) return null
  const [, ip, stamp, method, path, status] = match
  return { ip, stamp, time: stamp?.match(/:(\d{2}:\d{2}:\d{2})(?:\s|$)/)?.[1], method, path, status }
}
