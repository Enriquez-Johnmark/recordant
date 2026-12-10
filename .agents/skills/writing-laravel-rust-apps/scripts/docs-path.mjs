// Prints the docs directory bundled with the laravel-rust version in Cargo.lock.
// Run from the repository root: node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs
//
// It asks Cargo for the package metadata without touching the network
// (--offline), so it only reads crates that are already downloaded. Run
// `cargo fetch --locked` first on a new machine.

import { execFileSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import path from 'node:path';

let metadata;
try {
    metadata = JSON.parse(
        execFileSync('cargo', ['metadata', '--format-version', '1', '--offline', '--locked'], {
            encoding: 'utf8',
            maxBuffer: 64 * 1024 * 1024,
            stdio: ['ignore', 'pipe', 'inherit'],
        }),
    );
} catch {
    console.error('cargo metadata failed: run `cargo fetch --locked` first');
    process.exit(1);
}

const framework = metadata.packages.find((pkg) => pkg.name === 'laravel-rust');
if (!framework) {
    console.error('laravel-rust is not a dependency of this project');
    process.exit(1);
}

const docs = path.join(path.dirname(framework.manifest_path), 'docs');
if (!existsSync(path.join(docs, 'documentation.md'))) {
    console.error(`no bundled docs at ${docs}`);
    process.exit(1);
}

console.log(docs);
