import { readIncrementally } from './readIncrementally'
import { createRowProjection } from './rowProjection'

export const createWorkerConversation = (rootId: string, workerId: string) =>
  readIncrementally(() => {
    const projection = createRowProjection(rootId, workerId)
    return { apply: projection.apply, result: projection.rows }
  })
