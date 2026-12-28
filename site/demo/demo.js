import {inspect, budget} from '../inspect.js'

const scenario = document.querySelector('#case')
const status = document.querySelector('[role=status]')
const request = document.querySelector('#request')
const ledger = document.querySelector('#ledger')
const descriptions = {
  success: 'The provider reported usage. The ledger replaced the reservation with the final charge.',
  'rate-fallback': 'The OpenAI mock returned 429, then 503. The Anthropic mock completed the request. Both earlier reservations remain unresolved. Real upstreams stop after ambiguous HTTP failures.',
  postcommit: 'The stream broke after HTTP 200. Waybrace closed the stream without a second dispatch or a fabricated completion. The reservation remains unresolved.',
  budget: 'The reservation exceeded the daily limit. Waybrace returned 403 before contacting a provider.'
}
let generation = 0
async function show() {
  const current = ++generation
  const name = scenario.value
  request.replaceChildren()
  ledger.replaceChildren()
  status.textContent = 'Reading recording…'
  try {
    const response = await fetch('./' + name + '.json', {mode:'same-origin',credentials:'omit'})
    if (!response.ok) throw new Error()
    const data = await response.json()
    if (current !== generation) return
    const w = data.workload
    if (name === 'duplicate') {
      status.textContent = 'A stream broke after HTTP ' + w.original_status +
        '. After restart, the same key submitted the same identifier. Total mock dispatches ' +
        w.dispatches + ' · Durable markers ' + w.markers + '. The original liability remains open.'
    } else if (name === 'tenant') {
      status.textContent = 'One stream filled the first tenant’s slot. Waybrace denied ' +
        w.tenant_rejections + ' sibling requests. The second tenant received HTTP ' +
        w.peer_status + ' on the request below. The sibling received HTTP ' + w.recovered_status +
        ' after timeout. Total mock dispatches ' + w.dispatches + '.'
    } else status.textContent = descriptions[name]
    inspect(request, data.inspection)
    budget(ledger, data.budget)
  } catch {
    if (current === generation) status.textContent = 'Recording unavailable. Select a scenario or reset to retry.'
  }
}
scenario.onchange = show
document.querySelector('#reset').onclick = () => {
  scenario.selectedIndex = 0
  scenario.focus()
  show()
}
show()
