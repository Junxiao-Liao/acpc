import { MessageSquare, Plus } from 'lucide-react'

import { Button } from '../../../src/interface/actions/Button'
import { Badge } from '../../../src/interface/feedback/Badge'
import { EmptyState } from '../../../src/interface/feedback/EmptyState'
import { ErrorNotice } from '../../../src/interface/feedback/ErrorNotice'
import { Skeleton } from '../../../src/interface/feedback/Skeleton'
import { Spinner } from '../../../src/interface/feedback/Spinner'
import { StatusDot } from '../../../src/interface/feedback/StatusDot'
import { Sample } from './Sample'

export function FeedbackSamples() {
  return (
    <>
      <Sample title="Status">
        <Badge>3</Badge>
        <Badge tone="accent">On</Badge>
        <Badge tone="success">Ready</Badge>
        <Badge tone="warning">2</Badge>
        <Badge tone="danger">Failed</Badge>
        <Badge tone="info">New</Badge>
        <StatusDot state="working" label="Working" />
        <StatusDot state="waiting" label="Waiting for you" />
        <StatusDot state="unread" label="Unread" />
        <StatusDot state="online" label="Online" />
        <StatusDot state="offline" label="Offline" />
        <StatusDot state="failed" label="Failed" />
        <Spinner label="Loading" />
      </Sample>
      <Sample title="Loading">
        <Skeleton className="h-4 w-2/3" />
        <Skeleton className="h-4 w-full" />
        <Skeleton className="h-4 w-1/2" />
      </Sample>
      <Sample title="Error">
        <ErrorNotice
          title="The harness needs a sign-in."
          detail="claude-code-acp ended before it answered."
          actions={
            <>
              <Button variant="primary" size="small">
                Sign in
              </Button>
              <Button size="small">Try again</Button>
            </>
          }
        />
      </Sample>
      <Sample title="Empty">
        <EmptyState
          icon={MessageSquare}
          title="No chats in this project"
          text="Ask something to start the first one."
          action={<Button icon={Plus}>New chat</Button>}
        />
      </Sample>
    </>
  )
}
