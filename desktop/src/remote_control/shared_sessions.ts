import { remember, remembered, type SharedWith } from '../remembered'

const others = (id: string) =>
  Object.fromEntries(Object.entries(remembered().shared).filter(([known]) => known !== id))

const sharedWith = ({ address, email }: SharedWith): SharedWith => ({ address, email })

export const rememberShared = (id: string, account: SharedWith): void =>
  remember({ shared: { ...others(id), [id]: sharedWith(account) } })

export const forgetShared = (id: string): void => remember({ shared: others(id) })

export const forgetAllShared = (): void => remember({ shared: {} })

export function isSharedWith(id: string, { address, email }: SharedWith): boolean {
  const known = remembered().shared[id]
  return known !== undefined && known.address === address && known.email === email
}
