# OpenAI SDK clients

Follow the [local quickstart](quickstart.md) in the same shell. Protect the
gateway credential in the private header file created there. The examples
use that file directly and disable SDK retries. The server can already have
sent a billable request when a client sees an error.

The example aliases use loopback fixtures. Change `demo` to
`anthropic-demo` or `ollama-demo` to exercise those adapters. Keep the
client pointed at Waybrace and use a gateway key authorized for the alias.

For a guarded operation, send a fresh random `Idempotency-Key` header.
Keep that value and gateway credential together for the operation.
A 409 at reservation means a previous submission claimed the identifier.
It does not tell you whether the provider completed. Keep automatic
retries off. [Guard contract](reference.md#duplicate-dispatch-guard)

## Python

Run with `uv run --with openai==3.76.1 client.py "$workdir/gateway.header"`.

```python
from pathlib import Path
import sys
from openai import OpenAI

key = Path(sys.argv[1]).read_text().strip().removeprefix("Authorization: Bearer ")
client = OpenAI(base_url="http://127.0.0.1:8080/v1", api_key=key,
                max_retries=0, timeout=30)
request = dict(model="demo", messages=[{"role": "user", "content": "Hello"}],
               max_tokens=24)
result = client.chat.completions.create(**request)
print(result.choices[0].message.content)
for part in client.chat.completions.create(**request, stream=True):
    if part.choices:
        print(part.choices[0].delta.content or "", end="")
```

## JavaScript

Install `openai@7.82.1` in a local Node.js project and run
`node client.mjs "$workdir/gateway.header"`.

```js
import OpenAI from 'openai'
import { readFileSync } from 'node:fs'

const key = readFileSync(process.argv[2], 'utf8').trim().slice('Authorization: Bearer '.length)
const client = new OpenAI({ baseURL: 'http://127.0.0.1:8080/v1', apiKey: key,
  maxRetries: 0, timeout: 30000 })
const request = { model: 'demo', messages: [{role: 'user', content: 'Hello'}], max_tokens: 24 }
const result = await client.chat.completions.create(request)
console.log(result.choices[0].message.content)
const stream = await client.chat.completions.create({...request, stream: true})
for await (const part of stream) {
  process.stdout.write(part.choices[0]?.delta?.content ?? '')
}
```

The [compatibility table](reference.md#chat-request-and-provider-support)
covers the text subset. Tool calls, structured output contracts and the
Responses API are unsupported. Treat a broken stream as incomplete.
Inspect the request ID and ledger before deciding whether to submit again.
