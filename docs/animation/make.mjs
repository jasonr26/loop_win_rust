// Makes docs/menu.gif from menu.html, and the same in the other languages. Needs Playwright with Chromium, ffmpeg and
// gifsicle, and the fonts Inter and Noto Sans CJK:
//   node docs/animation/make.mjs [language]
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium } from 'playwright';

const RATE = 100 / 6; // GIFs count in hundredths of a second
const here = import.meta.dirname;
const colors = '[0]split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle';
const browser = await chromium.launch();
for (const language of process.argv[2] ? [process.argv[2]] : ['en', 'zh-Hans', 'zh-Hant']) {
  const frames = mkdtempSync(join(tmpdir(), 'loopwin-gif-'));
  const page = await browser.newPage();
  await page.goto(`file://${join(here, 'menu.html')}?${language}#still`);
  const count = Math.round(await page.evaluate('LENGTH') * RATE);
  for (let i = 0; i < count; i++) {
    const url = await page.evaluate(t => { draw(t); return document.getElementById('c').toDataURL('image/png'); }, i / RATE);
    writeFileSync(join(frames, `${String(i).padStart(4, '0')}.png`), url.split(',')[1], 'base64');
  }
  const raw = join(frames, 'raw.gif');
  execFileSync('ffmpeg', ['-v', 'error', '-y', '-framerate', '100/6', '-i', join(frames, '%04d.png'), '-lavfi', colors, raw]);
  execFileSync('gifsicle', ['-O3', '--lossy=30', raw, '-o', join(here, '..', language === 'en' ? 'menu.gif' : `menu.${language}.gif`)]);
  rmSync(frames, { recursive: true });
}
await browser.close();
