import {node, table, inspect, budget, money} from './inspect.js'

const $ = selector => document.querySelector(selector)
const main = $('main')
const details = $('#details')
const status = $('[role=status]')
let token = ''
let generation = 0
let screen = 'Requests'

function signOut() {
  generation++
  token = ''
  $('#credential').value = ''
  main.replaceChildren()
  details.replaceChildren()
  status.textContent = ''
  $('header').hidden = true
  $('#login').hidden = false
  $('#credential').focus()
}

async function get(path) {
  const result = await fetch('/v1/' + path, {headers:{Authorization:'Bearer ' + token},
    redirect:'error', cache:'no-store', credentials:'omit', mode:'same-origin'})
  if (!result.ok) throw new Error(String(result.status))
  // Keep all microdollar amounts exact, even above Number.MAX_SAFE_INTEGER.
  return JSON.parse(await result.text(), (key, value, context) => {
    if (key.endsWith('_micro') && typeof value === 'number') return context?.source ?? value
    return value
  })
}

function button(text, action, style) {
  const b = node('button', text, style)
  b.onclick = action
  return b
}

function requestLink(id) {
  const link = button(id.slice(3,7) + '…' + id.slice(-8), async () => {
    const current = ++generation
    details.replaceChildren(node('p', 'Reading request…'))
    try {
      const data = await get('requests/' + encodeURIComponent(id))
      if (current !== generation) return
      inspect(details, data)
      details.focus()
    } catch {
      if (current === generation) details.replaceChildren(node('p', 'Inspection unavailable. Refresh to retry.'))
    }
  }, 'link')
  link.title = id
  link.setAttribute('aria-label', 'Inspect ' + id)
  return link
}

function requests(snapshot) {
  const duplicates = snapshot.duplicate_requests ?? '—'
  const tenants = snapshot.tenant_capacity_denials ?? '—'
  main.append(node('p', 'Denied since startup · Duplicate requests ' + duplicates +
    ' · Tenant capacity ' + tenants, 'muted'))
  if (!snapshot.records_enabled) return main.append(node('p','Request recording is disabled.'))
  if (!snapshot.recent) return main.append(node('p', 'Request history unavailable. Refresh to retry.'))
  const input = node('input')
  input.type = 'search'
  input.maxLength = 64
  input.placeholder = 'Filter recent requests'
  input.setAttribute('aria-label', 'Filter recent requests')
  const output = node('div')
  main.append(input, output)
  function render(start) {
    generation++
    details.replaceChildren()
    const matches = snapshot.recent.filter(r =>
      [r.request_id,r.alias,r.target,r.delivery,r.http_status,r.accounting].join(' ').toLowerCase().includes(input.value.toLowerCase()))
    const page = matches.slice(start, start + 10)
    if (!page.length) return output.replaceChildren(node('p', input.value ? 'No matching requests.' : 'No recent requests.'))
    output.replaceChildren(table(['Request ID','Time (UTC)','Alias','Last target','Outcome','Attempts','Duration','Charge','Open'],
      page.map(r => [requestLink(r.request_id),new Date(r.captured_at*1000).toISOString().slice(11,19),
        r.alias,r.target,[r.http_status,r.delivery].filter(Boolean).join(' ') || 'Unknown',
        r.ordinal ?? 0,r.duration_ns == null ? '—' : (r.duration_ns/1e6).toFixed(2)+' ms',money(r.charged),money(r.pending)])))
    const controls = node('div',null,'row')
    controls.append(node('small', (start+1)+'–'+(start+page.length)+' of '+matches.length+' recent requests'))
    if (start) controls.append(button('Previous',()=>render(start-10)))
    if (start+10<matches.length) controls.append(button('Next',()=>render(start+10)))
    output.append(controls)
  }
  input.oninput = () => render(0)
  render(0)
}

function routes(data) {
  main.append(table(['Alias','Configured order'], data.aliases.map(a => [a.alias,
    a.routes.map(r => r.target + ' / ' + r.model + (r.weight_bps == null ? '' : ' ('+ r.weight_bps/100 +'%)')).join(' → ')])),
    node('small', 'Policy ' + data.revision, 'mono'), node('h2','Targets'),
    table(['Target','Provider','Circuit','Active','Available','Failures since start','Mean first event'],
      data.targets.map(t => [t.name,t.provider,t.breaker?.stage ?? 'Unknown',t.acquired,t.capacity-t.acquired,
        t.failures,t.first_event.mean_ms == null ? '—' : t.first_event.mean_ms.toFixed(2)+' ms'])))
}

function budgets([snapshot, open]) {
  budget(main,snapshot.budget)
  main.append(node('h2', 'Unresolved attempts'))
  if (!open.length) return main.append(node('p','No unresolved attempts.'))
  main.append(table(['Request','Target','State','Price revision','Open'],open.map(a => [
    requestLink(a.request_id),a.target,a.state,a.pricing_revision,money(a.reserved_micro)])),
    node('p','Showing up to 50 attempts. Stop the gateway and verify provider evidence before reconciling an uncertain attempt.'),
    node('pre','waybrace ledger --config gateway.toml unresolved --limit 20\nwaybrace ledger --config gateway.toml reconcile --attempt ID --charge-micro AMOUNT --reason provider-confirmed'))
}

function keys(data, cursors) {
  if (!data.keys.length) return main.append(node('p','No keys recorded.'))
  main.append(table(['Key ID','Aliases','Rate/s','Burst','Concurrency','Status','Daily limit','Settled today','Unresolved'],
    data.keys.map(({key:k,budget:b}) => [k.id,JSON.parse(k.aliases).join(', '),k.rate,k.burst,k.concurrency,
      k.revoked_at == null ? 'Active' : 'Revoked',money(b.limit_micro),money(b.settled_micro),money(b.unresolved_micro)])))
  if (cursors.length) main.append(button('Previous',()=>load('Keys',cursors.slice(0,-1))))
  if (data.more) main.append(button('Next',()=>load('Keys',[...cursors,data.keys.at(-1).key.id])))
}

async function load(name, cursors=[]) {
  const current = ++generation
  screen = name
  main.replaceChildren()
  details.replaceChildren()
  status.textContent = 'Loading…'
  try {
    const data = await ({Requests:()=>get('snapshot'),Routes:()=>get('routes'),
      Budgets:()=>Promise.all([get('snapshot'),get('unresolved')]),
      Keys:()=>get('keys/'+(cursors.at(-1) ? 'after-'+cursors.at(-1) : ''))})[screen]()
    if (current !== generation) return
    $('#login').hidden = true
    $('header').hidden = false
    for (const b of document.querySelectorAll('nav button')) {
      if (b.textContent === screen) b.setAttribute('aria-current','page')
      else b.removeAttribute('aria-current')
    }
    main.append(node('h1',screen))
    const stamp = new Date((data.generated_at ?? data[0]?.generated_at ?? Date.now()/1000)*1000)
    status.textContent = 'Snapshot · '+stamp.toISOString().slice(0,19).replace('T',' ')+' UTC'
    const views = {Requests:requests,Routes:routes,Budgets:budgets,Keys:keys}
    views[screen](data,cursors)
  } catch (error) {
    if (current !== generation) return
    if (error.message === '401' || !$('#login').hidden) signOut()
    status.textContent = error.message === '401' ? 'Check the operations token.' : 'Unable to load data. Try again.'
  }
}

$('#login').onsubmit = event => {
  event.preventDefault()
  token = $('#credential').value
  $('#credential').value = ''
  load('Requests')
}
$('#logout').onclick = signOut
$('#refresh').onclick = () => load(screen)
for (const b of document.querySelectorAll('nav button')) b.onclick = () => load(b.textContent)
window.addEventListener('pagehide', signOut)
