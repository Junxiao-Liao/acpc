import { type BrowserContext, test as base } from '@playwright/test'

const SERVED_PAGES = /^http:\/\/localhost:417[345]\//

export const keepPagesWhenTheNetworkChanges = (context: BrowserContext) =>
  context.route(SERVED_PAGES, async (route) => route.fulfill({ response: await route.fetch() }))

export const test = base.extend({
  context: async ({ context }, use) => {
    await keepPagesWhenTheNetworkChanges(context)
    await use(context)
    await context.unrouteAll({ behavior: 'ignoreErrors' })
  },
})
