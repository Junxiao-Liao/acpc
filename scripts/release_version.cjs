const fs = require('node:fs');
const path = require('node:path');

function fail(message) {
  console.error(`release version sync failed: ${message}`);
  process.exit(1);
}

const tag = process.argv[2];
if (!tag) {
  fail('usage: node scripts/release_version.cjs <release-tag>');
}
const version = tag;
const semver = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*)(?:\.(?:0|[1-9]\d*|\d*[A-Za-z-][0-9A-Za-z-]*))*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
if (!semver.test(version)) {
  fail(`tag must be a plain semver release tag, got ${tag}`);
}
if (process.argv.length !== 3) {
  fail('unexpected extra arguments');
}

const root = path.resolve(__dirname, '..');
let changed = false;

function writeIfChanged(file, next) {
  const before = fs.readFileSync(file, 'utf8');
  if (before !== next) {
    fs.writeFileSync(file, next);
    changed = true;
  }
}

function workspaceCargoToml(file) {
  const lines = fs.readFileSync(file, 'utf8').split('\n');
  const section = lines.indexOf('[workspace.package]');
  if (section < 0) {
    fail('Cargo.toml is missing [workspace.package]');
  }
  let replaced = 0;
  for (let index = section + 1; index < lines.length; index += 1) {
    if (lines[index].startsWith('[')) {
      break;
    }
    if (/^version = "[^"]+"$/.test(lines[index])) {
      lines[index] = `version = "${version}"`;
      replaced += 1;
      break;
    }
  }
  if (replaced !== 1) {
    fail('Cargo.toml workspace package version is missing');
  }
  writeIfChanged(file, lines.join('\n'));
}

function cargoLock(file) {
  const packages = new Set(['acpc', 'acpc-core', 'acpc-host-server', 'acpc-protocol']);
  const seen = new Set();
  const lines = fs.readFileSync(file, 'utf8').split('\n');
  let current = null;
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    if (line === '[[package]]') {
      current = null;
      continue;
    }
    const name = line.match(/^name = "(acpc(?:-core|-host-server|-protocol)?)"$/);
    if (name) {
      current = name[1];
      continue;
    }
    if (current && packages.has(current) && /^version = "[^"]+"$/.test(line)) {
      if (seen.has(current)) {
        fail(`Cargo.lock contains duplicate ${current} package entries`);
      }
      lines[index] = `version = "${version}"`;
      seen.add(current);
      current = null;
    }
  }
  for (const name of packages) {
    if (!seen.has(name)) {
      fail(`Cargo.lock is missing package ${name}`);
    }
  }
  writeIfChanged(file, lines.join('\n'));
}

function jsonVersion(file, nestedRoot) {
  const data = JSON.parse(fs.readFileSync(file, 'utf8'));
  if (typeof data.version !== 'string') {
    fail(`${path.relative(root, file)} is missing a top-level version`);
  }
  data.version = version;
  if (nestedRoot) {
    if (!data.packages || !data.packages[''] || typeof data.packages[''].version !== 'string') {
      fail(`${path.relative(root, file)} is missing packages[""].version`);
    }
    data.packages[''].version = version;
  }
  writeIfChanged(file, `${JSON.stringify(data, null, 2)}\n`);
}

function hostImage(file) {
  const before = fs.readFileSync(file, 'utf8');
  const image = /^(ACPC_HOST_IMAGE=ghcr\.io\/junxiao-liao\/acpc-host:).+$/m;
  if (!image.test(before)) {
    fail(`${path.relative(root, file)} is missing ACPC_HOST_IMAGE`);
  }
  writeIfChanged(file, before.replace(image, `$1${version}`));
}

workspaceCargoToml(path.join(root, 'Cargo.toml'));
cargoLock(path.join(root, 'Cargo.lock'));
jsonVersion(path.join(root, 'desktop', 'package.json'), false);
jsonVersion(path.join(root, 'desktop', 'package-lock.json'), true);
hostImage(path.join(root, 'deploy', '.env.example'));
hostImage(path.join(root, 'deploy', '.env.pages.example'));

console.log(changed ? `synced ${version}` : `already ${version}`);
