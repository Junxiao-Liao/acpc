import { openDetails } from '../support/actions'
import { desktop, type GalleryState, session } from './galleryStates'
import { inTurn, openMenu, openWorker, type Prepare, press } from './pageSteps'
import { SWARM_SESSION } from './samples/desktop'

const swarm = (name: string, prepare?: Prepare) =>
  desktop(`swarm-${name}`, session(SWARM_SESSION), prepare, { swarm: true })

export const openBoard: Prepare = async (page) => {
  await page.getByRole('region', { name: 'Swarm' }).getByRole('button').click()
  await page.getByRole('list', { name: 'Posts' }).waitFor()
}

const chooseSwarm: Prepare = inTurn(openMenu(/^Add$/), async (page) => {
  await page.getByRole('menuitem', { name: 'Swarm' }).click()
})

const writePost: Prepare = async (page) => {
  await page
    .getByRole('textbox', { name: 'Write to the board' })
    .fill('The station list of January has the same spaces.\nPlease look at it as well.')
}

export const SWARM_STATES: GalleryState[] = [
  desktop('swarm-start', '#/', chooseSwarm),
  swarm('conversation'),
  swarm('details', async (page) => {
    await openDetails(page)
  }),
  swarm('board', openBoard),
  swarm('board-writing', inTurn(openBoard, writePost)),
  swarm('board-recipients', inTurn(openBoard, press('To everyone'))),
  swarm(
    'board-members',
    inTurn(openBoard, async (page) => {
      await page.getByRole('heading', { name: 'Swarm', level: 2 }).getByRole('button').click()
    }),
  ),
  swarm('member', openWorker('parser')),
]
