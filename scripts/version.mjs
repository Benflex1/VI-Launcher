#!/usr/bin/env node
// Single-source version management.
//
// package.json is the source of truth. Every other manifest is derived from it:
//   npm run version:check          verify all manifests agree
//   npm run version:set -- 0.5.0-alpha.1
//
// Arch package versions cannot contain a hyphen, so a SemVer pre-release
// "0.5.0-alpha.1" is written to PKGBUILD/.SRCINFO as "0.5.0_alpha.1".

import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { dirname, join } from 'node:path'

const root = dirname(dirname(fileURLToPath(import.meta.url)))
const read = path => readFileSync(join(root, path), 'utf8')
const write = (path, text) => writeFileSync(join(root, path), text)

const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/
const archVersion = version => version.replaceAll('-', '_')

// Each entry reads the current version out of a file and renders the file with
// a new version. Everything outside the version field is preserved verbatim.
const manifests = [
  {
    path: 'package-lock.json',
    get: text => JSON.parse(text).version,
    set: (text, version) => {
      const lock = JSON.parse(text)
      lock.version = version
      if (lock.packages?.['']) lock.packages[''].version = version
      return `${JSON.stringify(lock, null, 2)}\n`
    },
  },
  {
    path: 'src-tauri/Cargo.toml',
    get: text => /^\[package\][\s\S]*?^version = "([^"]+)"/m.exec(text)?.[1],
    set: (text, version) =>
      text.replace(/(^\[package\][\s\S]*?^version = ")[^"]+(")/m, `$1${version}$2`),
  },
  {
    path: 'src-tauri/Cargo.lock',
    get: text => /\[\[package\]\]\nname = "vi-launcher"\nversion = "([^"]+)"/.exec(text)?.[1],
    set: (text, version) =>
      text.replace(
        /(\[\[package\]\]\nname = "vi-launcher"\nversion = ")[^"]+(")/,
        `$1${version}$2`,
      ),
  },
  {
    path: 'src-tauri/tauri.conf.json',
    get: text => JSON.parse(text).version,
    // Targeted replacement keeps the file's existing hand-formatted layout.
    set: (text, version) => text.replace(/("version": ")[^"]+(")/, `$1${version}$2`),
  },
  {
    path: 'packaging/arch/PKGBUILD',
    get: text => /^pkgver=(.+)$/m.exec(text)?.[1],
    set: (text, version) => text.replace(/^pkgver=.+$/m, `pkgver=${archVersion(version)}`),
  },
  {
    path: 'packaging/arch/.SRCINFO',
    get: text => /^\tpkgver = (.+)$/m.exec(text)?.[1],
    set: (text, version) => text.replace(/^\tpkgver = .+$/m, `\tpkgver = ${archVersion(version)}`),
  },
]

function current() {
  return JSON.parse(read('package.json')).version
}

function check() {
  const expected = current()
  let failed = false
  for (const manifest of manifests) {
    const actual = manifest.get(read(manifest.path))
    if (actual === undefined || actual !== expected && !(manifest.path.startsWith('packaging/arch') && actual === archVersion(expected))) {
      failed = true
      console.error(`${manifest.path}: ${actual ?? 'missing'} (expected ${expected})`)
    } else {
      console.log(`${manifest.path}: ${actual}`)
    }
  }
  if (failed) {
    console.error('Version mismatch. Run: npm run version:set -- <version>')
    process.exit(1)
  }
  console.log(`All manifests agree on ${expected}.`)
}

function set(version) {
  if (!version || !SEMVER.test(version)) {
    console.error('Usage: npm run version:set -- <major.minor.patch[-pre.release]>')
    process.exit(2)
  }
  const packageJson = JSON.parse(read('package.json'))
  packageJson.version = version
  write('package.json', `${JSON.stringify(packageJson, null, 2)}\n`)
  for (const manifest of manifests) {
    write(manifest.path, manifest.set(read(manifest.path), version))
  }
  console.log(`Set every manifest to ${version} (Arch: ${archVersion(version)}).`)
}

const [command, value] = process.argv.slice(2)
if (command === 'check') check()
else if (command === 'set') set(value)
else {
  console.error('Usage: version.mjs check | version.mjs set <version>')
  process.exit(2)
}
