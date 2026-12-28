import { remember, remembered, type SharedWith } from '../remembered'

const others = (id: string) =>
  Object.fromEntries(Object.entries(remembered().shared).filter(([known]) => known !== id))

const sharedWith = ({ address, name }: SharedWith): SharedWith => ({ address, name })

export const rememberShared = (id: string, account: SharedWith): void =>
  remember({ shared: { ...others(id), [id]: sharedWith(account) } })

export const forgetShared = (id: string): void => remember({ shared: others(id) })

export const forgetAllShared = (): void => remember({ shared: {} })

export function isSharedWith(id: string, { address, name }: SharedWith): boolean {
  const known = remembered().shared[id]
  return known !== undefined && known.address === address && known.name === name
}
