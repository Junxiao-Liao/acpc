import { Component, type ReactNode, Suspense } from 'react'

import { Button } from '../../interface/actions/Button'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { STRINGS } from '../../strings'
import { Page } from './Page'

export class PageBoundary extends Component<
  { loading?: ReactNode; children: ReactNode },
  { failed: boolean }
> {
  state = { failed: false }

  static getDerivedStateFromError() {
    return { failed: true }
  }

  render() {
    if (this.state.failed)
      return (
        <Page title="">
          <div role="alert">
            <EmptyState
              title={STRINGS.frame.pageFailed}
              action={
                <Button variant="primary" onClick={() => window.location.reload()}>
                  {STRINGS.frame.reload}
                </Button>
              }
            />
          </div>
        </Page>
      )
    return (
      <Suspense fallback={this.props.loading ?? <Page title="">{null}</Page>}>
        {this.props.children}
      </Suspense>
    )
  }
}
