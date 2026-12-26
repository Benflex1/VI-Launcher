import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { repeat } from './repeat'

function show(state: 'visible' | 'hidden') {
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(state)
  document.dispatchEvent(new Event('visibilitychange'))
}

describe('repeat', () => {
  beforeEach(() => { vi.useFakeTimers() })
  afterEach(() => { vi.useRealTimers(); vi.restoreAllMocks() })

  it('looks at once and again after the time it answered', async () => {
    const look = vi.fn(async () => 100)
    const end = repeat(look)
    expect(look).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(250)
    expect(look).toHaveBeenCalledTimes(3)
    end()
    await vi.advanceTimersByTimeAsync(1000)
    expect(look).toHaveBeenCalledTimes(3)
  })

  it('leaves no timer behind a minimised window and goes on when it is back', async () => {
    const look = vi.fn(async () => 100)
    const end = repeat(look)
    await vi.advanceTimersByTimeAsync(0)
    show('hidden')
    expect(vi.getTimerCount()).toBe(0)
    await vi.advanceTimersByTimeAsync(5000)
    expect(look).toHaveBeenCalledTimes(1)
    show('visible')
    expect(look).toHaveBeenCalledTimes(2)
    end()
  })

  it('keeps no timer when the window was minimised while it looked', async () => {
    let answer = (_: number) => {}
    const look = vi.fn(() => new Promise<number>(resolve => { answer = resolve }))
    const end = repeat(look)
    show('hidden')
    answer(100)
    await vi.advanceTimersByTimeAsync(0)
    expect(vi.getTimerCount()).toBe(0)
    show('visible')
    expect(look).toHaveBeenCalledTimes(2)
    // One look at a time, whatever happens to the window.
    show('hidden')
    show('visible')
    expect(look).toHaveBeenCalledTimes(2)
    end()
  })
})
