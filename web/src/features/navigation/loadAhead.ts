import { Component, type ComponentType, createElement, lazy, useEffect } from 'react'

const QUIET_MOMENT_MS = 1200

type Loadable = { load: () => Promise<unknown> }

export function loadAhead<Props extends object>(
  importPart: () => Promise<ComponentType<Props>>,
): ComponentType<Props> & Loadable {
  let loaded: ComponentType<Props> | undefined
  const load = async () => {
    loaded ??= await importPart()
    return { default: loaded as ComponentType<object> }
  }
  const waiting = lazy(load)
  return class extends Component<Props> {
    static load = load
    shown = loaded ?? waiting
    render() {
      return createElement(this.shown as ComponentType<Props>, this.props)
    }
  }
}

export function useLoadAhead(parts: readonly Loadable[]): void {
  useEffect(() => {
    const timer = window.setTimeout(() => {
      for (const part of parts) void part.load().catch(() => {})
    }, QUIET_MOMENT_MS)
    return () => window.clearTimeout(timer)
  }, [parts])
}
