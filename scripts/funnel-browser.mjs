#!/usr/bin/env node
// Open a page as if it came through Tailscale Funnel: every request to the app's origin carries
// `Tailscale-Funnel-Request: ?1`, the header that `tailscale serve` adds. Requests to other hosts, such as the fonts, go
// without it, as they do in production. The server must run with REGENTS_PUBLIC_ACCESS=true, or the app answers 403.
//
//   node scripts/funnel-browser.mjs <url> [screenshot.png] [--tailnet] [--state <file.json>] [--step "<action>" ...]
//
// --state keeps the cookies between runs: it loads the file when it exists and saves it at the end.
//
// Each step runs in order, before the screenshot:
//   fill <label>=<value>   types into the field with that accessible label
//   click <name>           clicks the button or link with that accessible name
//   wait <text>            waits until the text is visible
//   print <css selector>   prints the text of the first match, such as `code` for the TOTP secret
//   shot <file.png>        takes a screenshot now
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const { chromium } = (() => {
    try {
        return require('playwright');
    } catch {
        return require('/opt/node-tools/node_modules/playwright');
    }
})();

const args = process.argv.slice(2);
const steps = [];
const positional = [];
let tailnet = false;
let state;
for (let i = 0; i < args.length; i++) {
    if (args[i] === '--step') steps.push(args[++i]);
    else if (args[i] === '--tailnet') tailnet = true;
    else if (args[i] === '--state') state = args[++i];
    else positional.push(args[i]);
}
const [url, screenshot] = positional;
if (!url) {
    console.error(
        'usage: node scripts/funnel-browser.mjs <url> [screenshot.png] [--tailnet] [--state <file.json>] [--step "<action>" ...]',
    );
    process.exit(2);
}

const browser = await chromium.launch();
const context = await browser.newContext({
    viewport: { width: 1280, height: 800 },
    deviceScaleFactor: 2,
    storageState: state && existsSync(state) ? state : undefined,
});
if (!tailnet) {
    const origin = new URL(url).origin;
    await context.route('**/*', (route) => {
        const request = route.request();
        if (new URL(request.url()).origin !== origin) return route.continue();

        return route.continue({ headers: { ...request.headers(), 'tailscale-funnel-request': '?1' } });
    });
}
const page = await context.newPage();
page.on('console', (message) => {
    if (message.type() === 'error') console.log(`console error: ${message.text()}`);
});
page.on('pageerror', (error) => console.log(`page error: ${error.message}`));

try {
    const response = await page.goto(url, { waitUntil: 'networkidle' });
    console.log(`GET ${url} -> ${response?.status()}`);
    for (const step of steps) {
        const [action, ...rest] = step.split(' ');
        const argument = rest.join(' ');
        if (action === 'fill') {
            const at = argument.indexOf('=');
            await page.getByLabel(argument.slice(0, at), { exact: true }).fill(argument.slice(at + 1));
        } else if (action === 'click') {
            const before = page.url();
            await page
                .getByRole('button', { name: argument })
                .or(page.getByRole('link', { name: argument }))
                .first()
                .click();
            // An Inertia visit changes the URL after its XHR; a click that stays on the page just times out here.
            await page.waitForURL((next) => next.href !== before, { timeout: 5000 }).catch(() => {});
            await page.waitForLoadState('networkidle');
        } else if (action === 'wait') {
            await page.getByText(argument).first().waitFor();
        } else if (action === 'print') {
            console.log(`print: ${(await page.locator(argument).first().textContent())?.trim()}`);
        } else if (action === 'shot') {
            await page.screenshot({ path: argument, fullPage: true });
        } else {
            throw new Error(`unknown step: ${step}`);
        }
        console.log(`step ok: ${action}`);
    }
    console.log(`at ${page.url()}`);
    if (screenshot) {
        await page.screenshot({ path: screenshot, fullPage: true });
        console.log(`screenshot: ${screenshot}`);
    }
    if (state) await context.storageState({ path: state });
} finally {
    await browser.close();
}
