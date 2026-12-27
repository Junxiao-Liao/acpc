import { useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { LoadProblem } from '../../interface/feedback/LoadProblem'
import { Meter } from '../../interface/feedback/Meter'
import { STRINGS } from '../../strings'
import { changeLimits, readServer } from './api'
import { LimitsDialog } from './LimitsDialog'
import { MEGABYTE, sizeText } from './sizes'
import { useServerValue } from './useServerValue'

const TEXT = STRINGS.administration.server

const timeText = (seconds: number) =>
  new Date(seconds * 1000).toLocaleString(STRINGS.common.locale, {
    dateStyle: 'medium',
    timeStyle: 'short',
  })

const Value = ({ text }: { text: string }) => (
  <span className="text-text-secondary tabular-nums">{text}</span>
)

function Amount({ title, used, total }: { title: string; used: number; total: number }) {
  const text = TEXT.of(sizeText(used), sizeText(total))
  return (
    <SettingRow title={title}>
      <Value text={text} />
      <Meter label={title} text={text} used={used} total={total} />
    </SettingRow>
  )
}

export function ServerSettings() {
  const server = useServerValue(readServer)
  const [changing, setChanging] = useState(false)
  if (server.value === null)
    return server.failed ? <LoadProblem text={TEXT.notLoaded} retry={server.load} /> : null
  const { version, last_backup_at: lastBackup, memory, disk, parts, limits, people } = server.value

  return (
    <>
      <SettingGroup>
        <SettingRow title={TEXT.version}>
          <Value text={version} />
        </SettingRow>
        {lastBackup !== null && (
          <SettingRow title={TEXT.lastBackup}>
            <Value text={timeText(lastBackup)} />
          </SettingRow>
        )}
        <Amount title={TEXT.memory} {...memory} />
        <Amount title={TEXT.disk} {...disk} />
      </SettingGroup>
      <SettingGroup title={TEXT.diskUse}>
        {parts.map(({ name, bytes }) => (
          <SettingRow key={name} title={TEXT.parts[name]}>
            <Value text={sizeText(bytes)} />
          </SettingRow>
        ))}
      </SettingGroup>
      <SettingGroup
        title={TEXT.limits}
        trailing={
          <Button size="small" onClick={() => setChanging(true)}>
            {TEXT.changeLimits}
          </Button>
        }
      >
        <SettingRow title={TEXT.chatLimit}>
          <Value text={sizeText(limits.chat_mb * MEGABYTE)} />
        </SettingRow>
        <SettingRow title={TEXT.personLimit}>
          <Value text={sizeText(limits.person_mb * MEGABYTE)} />
        </SettingRow>
        <SettingRow title={TEXT.everybodyLimit}>
          <Value text={sizeText(limits.everybody_mb * MEGABYTE)} />
        </SettingRow>
      </SettingGroup>
      {people.length > 0 && (
        <SettingGroup title={TEXT.people}>
          {people.map(({ email, bytes }) => (
            <Amount key={email} title={email} used={bytes} total={limits.person_mb * MEGABYTE} />
          ))}
        </SettingGroup>
      )}
      {changing && (
        <LimitsDialog
          limits={limits}
          working={server.working}
          onClose={() => setChanging(false)}
          onSave={(next) => server.change(() => changeLimits(next), TEXT.notSaved)}
        />
      )}
    </>
  )
}
