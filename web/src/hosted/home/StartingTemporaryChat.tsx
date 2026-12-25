import { ConversationFrame } from '../../features/conversation/ConversationFrame'
import { Composer } from '../../features/conversation/composer/Composer'
import { Greeting } from '../../features/home/Greeting'
import { STRINGS } from '../../strings'

export function StartingTemporaryChat() {
  return (
    <ConversationFrame
      label={STRINGS.frame.temporary}
      title={STRINGS.frame.temporary}
      intro={
        <Greeting
          title={STRINGS.home.temporaryGreeting}
          note={STRINGS.home.temporaryNote(undefined)}
        />
      }
      footer={
        <Composer
          draft=""
          setDraft={() => {}}
          onSend={async () => false}
          disabled
          sending={false}
          tone="temporary"
          placeholder={STRINGS.home.placeholder}
        />
      }
    />
  )
}
