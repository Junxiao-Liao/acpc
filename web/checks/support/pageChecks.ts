import AxeBuilder from '@axe-core/playwright'
import { expect, type Page } from '@playwright/test'

export async function expectAccessible(page: Page): Promise<void> {
  const { violations } = await new AxeBuilder({ page })
    .exclude('iframe')
    .exclude('[data-base-ui-focus-guard]')
    .analyze()
  const grave = violations
    .filter(({ impact }) => impact === 'serious' || impact === 'critical')
    .map(({ id, nodes }) => `${id}: ${nodes.map((node) => node.target.join(' ')).join(' | ')}`)
  expect(grave).toEqual([])
}

const tooWideElements = (page: Page): Promise<string[]> =>
  page.evaluate(() =>
    [document.documentElement, ...document.querySelectorAll<HTMLElement>('body *')]
      .filter((element) => {
        const { overflowY } = getComputedStyle(element)
        const scrollsDown = overflowY === 'auto' || overflowY === 'scroll'
        const mayScrollSideways =
          element.closest('pre, table, textarea, select, section[tabindex="0"]') !== null
        const wider = element.scrollWidth > element.clientWidth + 1
        return wider && !mayScrollSideways && (scrollsDown || element === document.documentElement)
      })
      .map((element) => `${element.tagName}.${element.className}`),
  )

export async function expectNoSidewaysScroll(page: Page): Promise<void> {
  await expect.poll(() => tooWideElements(page)).toEqual([])
}

export async function expectNothingStored(page: Page) {
  const stored = await page.evaluate(() => localStorage.length + sessionStorage.length)
  expect(stored).toBe(0)
}

const drawTwice = (page: Page): Promise<void> =>
  page.evaluate(
    () => new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(() => drawn()))),
  )

const finishTransitions = (page: Page): Promise<number> =>
  page.evaluate(() => {
    const running = document
      .getAnimations()
      .filter((animation) => animation instanceof CSSTransition)
    for (const transition of running) transition.finish()
    return running.length
  })

async function untilNoTransitionRuns(page: Page): Promise<void> {
  await drawTwice(page)
  await expect
    .poll(
      async () => {
        const running = await finishTransitions(page)
        await drawTwice(page)
        return running
      },
      { message: 'transitions that still ran' },
    )
    .toBe(0)
}

export async function changeColors(page: Page, colorScheme: 'light' | 'dark'): Promise<void> {
  await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' })
  await untilNoTransitionRuns(page)
}
