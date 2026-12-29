// Makes docs/menu.gif from menu.html. Needs Playwright with Chromium, ffmpeg and gifsicle:
//   node docs/animation/make.mjs
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';

const RATE = 100 / 6; // GIFs count in hundredths of a second
const here = import.meta.dirname;
const frames = mkdtempSync(join(tmpdir(), 'loopwin-gif-'));
const browser = await chromium.launch();
const page = await browser.newPage();
await page.goto(`file://${join(here, 'menu.html')}#still`);
const count = Math.round(await page.evaluate('LENGTH') * RATE);
for (let i = 0; i < count; i++) {
  const url = await page.evaluate(t => { draw(t); return document.getElementById('c').toDataURL('image/png'); }, i / RATE);
  writeFileSync(join(frames, `${String(i).padStart(4, '0')}.png`), url.split(',')[1], 'base64');
}
await browser.close();
const raw = join(frames, 'raw.gif');
const colors = '[0]split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle';
execFileSync('ffmpeg', ['-v', 'error', '-y', '-framerate', '100/6', '-i', join(frames, '%04d.png'), '-lavfi', colors, raw]);
execFileSync('gifsicle', ['-O3', '--lossy=30', raw, '-o', join(here, '..', 'menu.gif')]);
rmSync(frames, { recursive: true });
