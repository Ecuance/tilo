#!/usr/bin/env node
// Lance la CLI Tauri depuis ui/ en lui indiquant le dossier de l'application Rust (../src-tauri)
// et celui du front (ui/). Usage : npm run tauri -- dev | build | info
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {run} from '@tauri-apps/cli';

const ui = join(dirname(fileURLToPath(import.meta.url)), '..');
process.env.TAURI_APP_PATH ??= join(ui, '..', 'src-tauri');
process.env.TAURI_FRONTEND_PATH ??= ui;

try {
  await run(process.argv.slice(2), 'tauri');
} catch (e) {
  console.error(e instanceof Error ? e.message : e);
  process.exitCode = 1;
}
