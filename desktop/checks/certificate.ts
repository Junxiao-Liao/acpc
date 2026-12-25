import { execFileSync } from 'node:child_process'
import { X509Certificate } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import path from 'node:path'

const ONE_DAY_FOR_THIS_COMPUTER =
  '-x509 -newkey rsa:2048 -nodes -subj /CN=127.0.0.1 -addext subjectAltName=IP:127.0.0.1 -days 1'

export function createCertificate() {
  const directory = mkdtempSync(path.join(tmpdir(), 'acpc-desktop-'))
  const keyPath = path.join(directory, 'key.pem')
  const certPath = path.join(directory, 'cert.pem')
  execFileSync(
    'openssl',
    ['req', ...ONE_DAY_FOR_THIS_COMPUTER.split(' '), '-keyout', keyPath, '-out', certPath],
    { stdio: 'pipe' },
  )
  const cert = readFileSync(certPath)
  return {
    key: readFileSync(keyPath),
    cert,
    certPath,
    fingerprint: new X509Certificate(cert).fingerprint256,
    remove: () => rmSync(directory, { recursive: true, force: true }),
  }
}
