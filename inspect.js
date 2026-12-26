// The public viewer and the local console render the same sanitized inspection.
export function node(tag, text, className) {
  const item = document.createElement(tag)
  if (text != null) item.textContent = text
  if (className) item.className = className
  return item
}

export function table(headers, rows) {
  const wrap = node('div', null, 'scroll')
  wrap.tabIndex = 0
  wrap.setAttribute('role', 'region')
  wrap.setAttribute('aria-label', headers.join(', '))
  const grid = node('table')
  const head = grid.createTHead().insertRow()
  for (const title of headers) {
    const th = node('th', title)
    th.scope = 'col'
    head.append(th)
  }
  const body = grid.createTBody()
  for (const row of rows) {
    const tr = body.insertRow()
    for (const value of row) tr.insertCell().append(value ?? '—')
  }
  wrap.append(grid)
  return wrap
}

export function money(value) {
  if (value == null) return '—'
  if (typeof value === 'number' && !Number.isSafeInteger(value)) return 'See ledger'
  const s = String(value).padStart(7, '0')
  return '$' + s.slice(0, -6) + '.' + s.slice(-6)
}

export function budget(parent, data) {
  if (!data) return parent.append(node('p', 'Budget snapshot unavailable.'))
  const day = new Date(data.day_utc * 86400000).toISOString().slice(0, 10)
  parent.append(node('h2', 'Instance budget'), node('p', day + ' UTC · Open exposure includes earlier days.', 'muted'),
    table(['Daily limit','Settled','Reserved','Unresolved','Remaining'],
      [['limit','settled','reserved','unresolved','remaining'].map(key => money(data[key + '_micro']))]))
}

function describe(event) {
  const attempt = 'Attempt ' + event.ordinal + ' · '
  switch (event.event) {
    case 'decision': {
      const result = event.result
      const choice = {dispatch:'Select attempt ' + result.value, advance:'Advance to next target',
        skip:'Skip · ' + result.value, stop:'Stop · ' + result.value,
        wait_until:'Wait until ' + (result.value / 1e6).toFixed(2) + ' ms'}[result.kind]
      return event.target + ' · Circuit ' + event.breaker.stage + ' · ' + choice
    }
    case 'stage': return attempt + event.phase.replaceAll('_', ' ')
    case 'breaker_admission': return attempt + 'circuit admitted, generation ' + event.generation
    case 'accounting': return attempt + event.state + ' · usage ' + event.evidence
    case 'attempt_end': return attempt + (event.outcome.failure?.kind ?? event.outcome.kind)
    case 'provider_completed': return attempt + 'provider completed'
    default: return event.event
  }
}

export function inspect(parent, data) {
  const t = data.trace
  const entries = data.accounting
  parent.replaceChildren(node('h2', 'Request details'))
  if (t) {
    parent.append(node('code', t.request_id), node('p',
      [t.alias, t.http_status ? 'HTTP ' + t.http_status : 'No response headers',
       'Delivery ' + (t.delivery ?? 'unknown'), data.trace_status + ' trace'].join(' · ')))
  } else parent.append(node('p', data.trace_status.replaceAll('_', ' ')))
  if (entries.length) {
    parent.append(table(['Attempt','Target','State','Reservation','Charge','Evidence','Price revision'],
      entries.map(a => [a.ordinal,a.target,a.state,money(a.reserved_micro),money(a.charge_micro),a.evidence_kind,a.pricing_revision])))
  } else parent.append(node('p', 'No ledger attempts recorded.'))
  if (!t) return
  const events = t.events.map(e => node('li', describe(e)))
  if (t.committed_after != null) {
    const marker = node('li')
    marker.append(node('strong', 'Response committed · HTTP ' + t.http_status))
    events.splice(t.committed_after, 0, marker)
  } else if (t.committed) parent.append(node('p', 'Response committed. Event position unavailable.'))
  const list = node('ol')
  list.append(...events)
  parent.append(node('h3', 'Recorded sequence'), list)
}
