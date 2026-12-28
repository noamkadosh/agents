import type { EngineInterface } from 'claude-code'

const COMPACT_CAP_MS = 10 * 60_000

// Never rejects, and gives up waiting after a bound: the message that follows goes out
// whether or not the conversation was compacted.
export function compactFirst($: EngineInterface, instructions: string) {
  return new Promise<void>(resolve => {
    // Past the bound the message is on its way: starting a compact then would land in its work.
    let over = false
    const bound = $.clock.after(COMPACT_CAP_MS, () => {
      over = true
      resolve()
    })
    const done = () => {
      bound.cancel()
      resolve()
    }
    const failed = (reason: unknown) => {
      $.ui.log(`planner-wake: not compacted: ${reason}`)
      done()
    }
    // Desktop app sessions refuse `$.session.compact` as "headless", but run the command. Any
    // other rejection may be the user's cancel or a failed request, which a second try would repeat.
    const refused = (reason: unknown) => {
      if (over) return
      if (!String(reason).includes('headless')) return failed(reason)
      return $.command.run({ command: 'compact', args: instructions }).then(result => {
        if (result.text) $.ui.log(`planner-wake: /compact: ${result.text}`)
        done()
      }, failed)
    }
    // Through `then`, so an engine without the call fails the same way as a rejection.
    void Promise.resolve()
      .then(() => $.session.compact({ instructions }))
      .then(result => (result.skip === undefined ? done() : failed(result.skip)), refused)
      .catch(failed)
  })
}
