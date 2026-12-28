"""Exercise the loopback console and static Pages project path with Chromium."""
import os
import sys
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from playwright.sync_api import sync_playwright
from release_lab import lab, ROOT


class Site(SimpleHTTPRequestHandler):
    def translate_path(self, path):
        if not path.startswith("/Waybrace/"):
            return str(ROOT / "site" / "missing")
        return SimpleHTTPRequestHandler.translate_path(self, path[len("/Waybrace"):])

    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=ROOT / "site", **kwargs)

    def log_message(self, *_args):
        pass


def fits(page):
    if axe := os.getenv("AXE_JS"):
        page.evaluate(Path(axe).read_text())
        issues = page.evaluate("""async () => (await axe.run({
          runOnly: {type:'tag', values:['wcag2a','wcag2aa','wcag21aa','wcag22aa']}
        })).violations.map(v => [v.id, v.nodes[0].target])""")
        assert not issues, issues
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    assert page.evaluate("""Array.from(document.querySelectorAll('.scroll'))
        .every(region => region.scrollWidth <= region.clientWidth || region.tabIndex === 0)""")


def console(browser, binary):
    with lab(binary, scenario="rate-fallback") as f:
        for alias in ["demo", "ollama-demo", "anthropic-demo", "open-only", "fallback-demo", "demo"]:
            assert f.chat(alias).status == 200
        assert f.chat(guard="browser").status == 200
        assert f.chat(guard="browser").status == 409
        page = browser.new_page(viewport={"width":1184, "height":624})
        page.set_default_timeout(5000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(f"http://127.0.0.1:{f.ops_port}/console/")
        page.locator("#credential").fill("invalid")
        page.keyboard.press("Enter")
        page.get_by_text("Check the operations token.").wait_for()
        page.locator("#credential").fill(f.ops_key)
        page.keyboard.press("Enter")
        page.locator("tbody tr").nth(5).wait_for()
        page.get_by_text("Duplicate requests 1",exact=False).wait_for()
        assert not page.locator("nav img, nav svg").count()
        assert not page.evaluate("localStorage.length || sessionStorage.length")
        assert f.ops_key not in page.content() and f.key not in page.content()
        fits(page)
        if "--capture" in sys.argv:
            page.screenshot(path=ROOT / "site/requests.png")
        page.locator("input[type=search]").fill("fallback-demo")
        assert page.locator("tbody tr").count() == 1
        page.locator("tbody button").first.click()
        page.get_by_text("Response committed", exact=False).wait_for()
        page.set_viewport_size({"width":360, "height":780})
        fits(page)
        for title, match in [("Routes", "Configured order"), ("Budgets", "Unresolved attempts"),
                             ("Keys", "synthetic"), ("Requests", "Request ID")]:
            page.get_by_role("button", name=title, exact=True).click()
            page.get_by_text(match, exact=True).first.wait_for()
            fits(page)
        page.locator("#refresh").click()
        page.locator("tbody tr").nth(5).wait_for()
        page.locator("#logout").click()
        assert page.locator("#credential").is_visible() and not page.locator("table").count()
        assert not errors, errors
        page.close()


def public(browser, base):
    for width in [360, 1280]:
        page = browser.new_page(viewport={"width":width, "height":900})
        page.set_default_timeout(5000)
        network = []
        page.on("request", lambda request: network.append(request.url))
        assert page.goto(base).ok
        assert page.evaluate("Array.from(document.images).every(i => i.naturalWidth > 0)")
        fits(page)
        release = page.get_by_role("link", name="Download Waybrace v1.1.0")
        assert release.get_attribute("href") == "https://github.com/orivstelq/Waybrace/releases/tag/v1.1.0"
        assert "git clone --branch v1.1.0" in page.locator("pre").inner_text()
        page.get_by_role("link",name="Try demo").focus()
        page.keyboard.press("Enter")
        page.wait_for_url(base + "demo/")
        assert page.url == base + "demo/"
        assert page.reload().ok
        for scenario, text in [("success", "provider completed"), ("rate-fallback", "throttled"),
                               ("postcommit", "malformed"), ("budget", "HTTP 403"),
                               ("duplicate", "HTTP 409"), ("tenant", "HTTP 200")]:
            page.locator("#case").select_option(scenario)
            if scenario in ("duplicate","tenant"):
                page.wait_for_function("() => document.querySelector('[role=status]').textContent.includes('Total mock dispatches')")
            page.locator("#request").get_by_text(text, exact=False).first.wait_for()
            page.locator("#ledger table").wait_for()
            fits(page)
        page.locator("#reset").click()
        page.get_by_text("provider completed", exact=False).first.wait_for()
        assert page.locator("#case").input_value() == "success"
        assert all(url.startswith(base) for url in network), network
        page.close()


with sync_playwright() as playwright:
    browser = playwright.chromium.launch(executable_path=os.getenv("CHROMIUM"))
    console(browser, Path(sys.argv[1]).resolve(strict=True))
    with ThreadingHTTPServer(("127.0.0.1", 0), Site) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        public(browser, f"http://127.0.0.1:{server.server_port}/Waybrace/")
        server.shutdown()
    browser.close()
    print("Console and public demo checks passed")
