import { createContext, useContext } from 'react'

import type { WorkerNode } from './types'

export const WorkersContext = createContext<ReadonlyMap<string, WorkerNode>>(new Map())

export const useWorkers = (): ReadonlyMap<string, WorkerNode> => useContext(WorkersContext)

export const useWorker = (id: string): WorkerNode | undefined => useWorkers().get(id)
