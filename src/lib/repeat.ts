/** Calls `look` now and again after as many milliseconds as it answers. While
 * the window is minimised or hidden nothing runs, not even a timer; it goes on
 * at once when the window is back. Returns what ends it. */
export function repeat(look: () => Promise<number>): () => void {
  let over = false
  let looking = false
  let timer: ReturnType<typeof setTimeout> | undefined
  const turn = async () => {
    if (over || looking || document.visibilityState !== 'visible') return
    looking = true
    try {
      const delay = await look()
      if (!over && document.visibilityState === 'visible') timer = setTimeout(turn, delay)
    } finally {
      looking = false
    }
  }
  const changed = () => { clearTimeout(timer); void turn() }
  document.addEventListener('visibilitychange', changed)
  void turn()
  return () => { over = true; clearTimeout(timer); document.removeEventListener('visibilitychange', changed) }
}
