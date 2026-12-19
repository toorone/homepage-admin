"""Make the README screenshots of homepage-admin.

Usage: python3 scripts/screenshots.py <repo dir> <output dir>

Runs target/release/homepage-admin (build it first with `cargo build --release`)
on a temporary copy of tests/fixtures/user, once with the dark theme and once
with the light one, and drives Chrome with Python Playwright. Set CHROME to the
Chrome/Chromium binary (default /usr/bin/google-chrome). The PNGs are full
resolution; compress them before committing (see CONTRIBUTING.md).
"""

import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import urllib.request

from playwright.sync_api import sync_playwright

PORT = 3001
BASE = f"http://localhost:{PORT}"
CHROME = os.environ.get("CHROME", "/usr/bin/google-chrome")
DESKTOP = {"width": 1440, "height": 900}
MOBILE = {"width": 390, "height": 844}


def start_server(repo, theme):
    """Start the admin on a fresh copy of the fixture with `theme`; return (process, temp dir)."""
    tmp = tempfile.mkdtemp(prefix="hpa-shot-")
    config = os.path.join(tmp, "config")
    shutil.copytree(os.path.join(repo, "tests/fixtures/user"), config)

    settings_path = os.path.join(config, "settings.yaml")
    with open(settings_path) as f:
        settings = f.read()
    settings = re.sub(r"(?m)^theme: .*$", f"theme: {theme}", settings)
    with open(settings_path, "w") as f:
        f.write(settings)

    env = dict(
        os.environ,
        CONFIG_DIR=config,
        ALLOWED_HOSTS=f"localhost:{PORT}",
        BIND=f"127.0.0.1:{PORT}",
        UPDATE_CHECK="false",
        HOMEPAGE_URL="http://homepage.example.lan",
    )
    binary = os.path.join(repo, "target/release/homepage-admin")
    proc = subprocess.Popen(
        [binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )
    for _ in range(50):
        try:
            urllib.request.urlopen(BASE + "/healthz", timeout=1)
            return proc, tmp
        except OSError:
            time.sleep(0.1)
    proc.terminate()
    raise SystemExit("the server did not start")


def stop_server(proc, tmp):
    proc.terminate()
    proc.wait()
    shutil.rmtree(tmp)


def open_page(page, path):
    page.goto(BASE + path)
    page.wait_for_load_state("networkidle")
    page.wait_for_timeout(400)


def shot(page, out, name):
    page.screenshot(path=os.path.join(out, name + ".png"))


def row_button(page, row_selector, index, button_selector):
    """Hover row `index` (its buttons show on hover) and return one of its buttons."""
    row = page.locator(row_selector).nth(index)
    row.hover()
    page.wait_for_timeout(300)
    return row.locator(button_selector)


def post_and_wait(page, url_part, action):
    """Run `action` and wait for the POST whose URL contains `url_part` to finish."""
    with page.expect_response(lambda r: url_part in r.url and r.request.method == "POST"):
        action()
    page.wait_for_timeout(800)


def confirm_dialog_ok(page):
    page.wait_for_selector("#confirm:not([hidden])")
    page.click("#confirm-ok")


def dark_shots(browser, repo, out):
    proc, tmp = start_server(repo, "dark")
    try:
        ctx = browser.new_context(
            viewport=DESKTOP, device_scale_factor=2, color_scheme="dark"
        )
        page = ctx.new_page()

        open_page(page, "/services")
        shot(page, out, "services-dark")

        # The edit panel of the first service.
        row_button(page, ".item.service", 0, ".icon-btn.edit").click()
        page.wait_for_selector("#panel form", state="visible")
        page.wait_for_timeout(600)
        shot(page, out, "edit-panel")

        # The delete confirmation, then the delete itself (a History entry).
        open_page(page, "/services")
        row_button(page, ".item.service", 2, ".icon-btn.danger").click()
        page.wait_for_selector("#confirm:not([hidden])")
        page.wait_for_timeout(400)
        shot(page, out, "confirm-dialog")
        post_and_wait(page, "/items/delete", lambda: page.click("#confirm-ok"))

        # Edit a service's description (another History entry).
        open_page(page, "/services")
        switch = page.locator(".item.service", has_text="Switch")
        switch.hover()
        page.wait_for_timeout(300)
        switch.locator(".icon-btn.edit").click()
        page.wait_for_selector("#panel form", state="visible")
        page.wait_for_timeout(400)
        page.locator("#panel [name='description']").fill(
            "Managed switch, core rack"
        )
        post_and_wait(
            page,
            "/services/save",
            lambda: page.locator("#panel button[type=submit]").click(),
        )

        # Duplicate a service.
        open_page(page, "/services")
        dup = row_button(page, ".item.service", 6, ".icon-btn[title=Duplicate]")
        post_and_wait(page, "/services/duplicate", dup.click)

        # The widget card picker, then the Date & time form.
        open_page(page, "/widgets")
        page.click("text=Add widget")
        page.wait_for_selector("#panel .kind-grid", state="visible")
        page.wait_for_timeout(600)
        shot(page, out, "widget-picker")
        open_page(page, "/widgets")
        row_button(page, ".item.service", 0, ".icon-btn.edit").click()
        page.wait_for_selector("#panel form", state="visible")
        page.wait_for_timeout(600)
        shot(page, out, "widget-form")

        open_page(page, "/history/services.yaml")
        shot(page, out, "history")
        ctx.close()
    finally:
        stop_server(proc, tmp)


def light_shots(browser, repo, out):
    proc, tmp = start_server(repo, "light")
    try:
        ctx = browser.new_context(
            viewport=DESKTOP, device_scale_factor=2, color_scheme="light"
        )
        page = ctx.new_page()
        open_page(page, "/services")
        shot(page, out, "services-light")
        open_page(page, "/bookmarks")
        shot(page, out, "bookmarks")
        open_page(page, "/settings")
        shot(page, out, "settings")
        ctx.close()

        mobile = browser.new_context(
            viewport=MOBILE,
            device_scale_factor=2,
            color_scheme="light",
            is_mobile=True,
            has_touch=True,
        )
        page = mobile.new_page()
        open_page(page, "/services")
        shot(page, out, "mobile")
        mobile.close()
    finally:
        stop_server(proc, tmp)


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    repo, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=CHROME, args=["--headless=new"])
        try:
            dark_shots(browser, repo, out)
            light_shots(browser, repo, out)
        finally:
            browser.close()


if __name__ == "__main__":
    main()
