import { env } from 'node:process'

import { chromium, expect, test } from '@playwright/test'

import { keepPagesWhenTheNetworkChanges } from './support/test'

test('the production build installs and launches as a standalone app', async ({
  baseURL,
}, testInfo) => {
  const origin = new URL('/', baseURL).href
  const context = await chromium.launchPersistentContext(testInfo.outputPath('chromium-profile'), {
    channel: 'chromium',
    args: ['--enable-devtools-pwa-handler'],
    env: {
      ...env,
      HOME: testInfo.outputPath('home'),
      XDG_DATA_HOME: testInfo.outputPath('xdg-data'),
      XDG_CONFIG_HOME: testInfo.outputPath('xdg-config'),
      XDG_DESKTOP_DIR: testInfo.outputPath('desktop'),
    },
  })
  try {
    await keepPagesWhenTheNetworkChanges(context)
    await context.route('**/api/auth/session', (route) => route.fulfill({ status: 401 }))
    const page = context.pages()[0] ?? (await context.newPage())
    await page.goto(origin)
    const cdp = await context.newCDPSession(page)
    const manifest = await cdp.send('Page.getAppManifest')
    expect(manifest.url).toBe(new URL('manifest.webmanifest', origin).href)
    expect(manifest.errors).toEqual([])
    const { installabilityErrors } = await cdp.send('Page.getInstallabilityErrors')
    expect(installabilityErrors).toEqual([])
    const sizes = await page.evaluate(async () =>
      Promise.all(
        [192, 512].map(async (size) => {
          const icon = new Image()
          icon.src = `/acpc-${size}.png`
          await icon.decode()
          return [icon.naturalWidth, icon.naturalHeight]
        }),
      ),
    )
    expect(sizes).toEqual([
      [192, 192],
      [512, 512],
    ])
    const manifestId = origin
    await cdp.send('PWA.install', { manifestId, installUrlOrBundleUrl: origin })
    await cdp.send('PWA.changeAppUserSettings', { manifestId, displayMode: 'standalone' })
    const [opened] = await Promise.all([
      context.waitForEvent('page'),
      cdp.send('PWA.launch', { manifestId }),
    ])
    await expect(opened).toHaveURL(origin)
    await expect(opened.getByLabel('Name')).toBeVisible()
    expect(await opened.evaluate(() => matchMedia('(display-mode: standalone)').matches)).toBe(true)
    expect(await opened.evaluate(() => caches.keys())).toEqual([])
    await cdp.send('PWA.uninstall', { manifestId })
  } finally {
    await context.close()
  }
})
