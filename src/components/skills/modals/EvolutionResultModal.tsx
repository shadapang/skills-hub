import { memo } from 'react'
import { Check, X, Clock, Copy, Download, Undo2, Sparkles } from 'lucide-react'
import { toast } from 'sonner'
import type { TFunction } from 'i18next'
import type { EvolutionBatchReportDto, EvolutionItemReportDto } from '../types'

type EvolutionResultModalProps = {
  open: boolean
  running: boolean
  report: EvolutionBatchReportDto | null
  onClose: () => void
  onFinalize: () => void
  t: TFunction
}

type StepStatus = 'ok' | 'fail' | 'waiting'

const stepDefs: { key: string; i18n: string }[] = [
  { key: 'peer', i18n: 'memory.evolution.step1' },
  { key: 'score', i18n: 'memory.evolution.step2' },
  { key: 'polish', i18n: 'memory.evolution.step3' },
  { key: 'ratchet', i18n: 'memory.evolution.step4' },
  { key: 'human', i18n: 'memory.evolution.step5' },
]

const getItemStepStatus = (
  item: EvolutionItemReportDto,
  stepKey: string,
): StepStatus => {
  if (!item.ok) return 'fail'
  switch (stepKey) {
    case 'peer':
      return 'ok'
    case 'score':
      return item.old_score !== undefined && item.old_score !== null ? 'ok' : 'waiting'
    case 'polish':
      return item.backup ? 'ok' : 'waiting'
    case 'ratchet':
      return item.accepted ? 'ok' : 'fail'
    case 'human':
      return 'ok'
    default:
      return 'waiting'
  }
}

const statusIcon = (status: StepStatus) => {
  if (status === 'ok') return <Check size={14} />
  if (status === 'fail') return <X size={14} />
  return <Clock size={14} />
}

const statusClass = (status: StepStatus) => `step-pill ${status}`

const EvolutionResultModal = ({
  open,
  running,
  report,
  onClose,
  onFinalize,
  t,
}: EvolutionResultModalProps) => {
  if (!open) return null

  const handleCopy = async () => {
    if (!report) return
    try {
      const text = JSON.stringify(report, null, 2)
      await navigator.clipboard.writeText(text)
      toast.success(t('memory.evolution.copyReport'), { duration: 1500 })
    } catch {
      toast.error(t('memory.evolution.copyReport'))
    }
  }

  const handleExport = () => {
    if (!report) return
    const blob = new Blob([JSON.stringify(report, null, 2)], { type: 'application/json' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `evolution-report-${Date.now()}.json`
    a.click()
    URL.revokeObjectURL(url)
    toast.info(t('memory.evolution.exportMd'), { duration: 1500 })
  }

  const handleStub = (label: string) => {
    toast.info(t('memory.evolution.notImplemented') + ` — ${label}`, { duration: 1500 })
  }

  const items = report?.items ?? []
  const totals = report
    ? { total: report.total, accepted: report.accepted, rejected: report.rejected, errored: report.errored }
    : { total: 0, accepted: 0, rejected: 0, errored: 0 }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal evolution-result-modal"
        onClick={(event) => event.stopPropagation()}
        role="dialog"
        aria-modal="true"
        aria-label={t('memory.evolution.modalTitle')}
      >
        <div className="modal-header">
          <div>
            <div className="modal-title">
              <Sparkles size={16} style={{ verticalAlign: 'text-bottom', marginRight: 6 }} />
              {t('memory.evolution.modalTitle')}
            </div>
            <div className="evolution-modal-subtitle">
              {t('memory.evolution.summary', totals)}
              {report && !report.llm_configured ? ` · ${t('memory.evolution.llmUnconfigured')}` : ''}
            </div>
          </div>
          <button
            className="modal-close"
            type="button"
            onClick={onClose}
            disabled={running}
            aria-label={t('cancel')}
          >
            ×
          </button>
        </div>

        <div className="modal-body">
          {running ? (
            <div className="evolution-running">{t('memory.evolution.running')}</div>
          ) : null}

          {!running && report ? (
            <>
              <div className="evolution-steps">
                {stepDefs.map((step, idx) => {
                  const aggregate = items.reduce(
                    (acc, item) => {
                      const status = getItemStepStatus(item, step.key)
                      acc[status] = (acc[status] ?? 0) + 1
                      return acc
                    },
                    {} as Record<StepStatus, number>,
                  )
                  const ok = aggregate.ok ?? 0
                  const fail = aggregate.fail ?? 0
                  const waiting = aggregate.waiting ?? 0
                  return (
                    <div className="step" key={step.key}>
                      <div className="step-head">
                        <span className="step-num">{idx + 1}</span>
                        <span className="step-title">{t(step.i18n)}</span>
                        <div className="step-stats">
                          {ok > 0 ? <span className={statusClass('ok')}>{statusIcon('ok')} {ok}</span> : null}
                          {fail > 0 ? <span className={statusClass('fail')}>{statusIcon('fail')} {fail}</span> : null}
                          {waiting > 0 ? <span className={statusClass('waiting')}>{statusIcon('waiting')} {waiting}</span> : null}
                        </div>
                      </div>
                    </div>
                  )
                })}
              </div>

              <div className="evolution-items">
                <div className="evolution-items-head">{t('memory.evolution.perSkill')}</div>
                <ul>
                  {items.map((item, idx) => (
                    <li key={`${item.skill}-${idx}`}>
                      <span className={`ev-pill ${item.accepted ? 'accepted' : item.ok ? 'rejected' : 'errored'}`}>
                        {item.accepted ? <Check size={11} /> : item.ok ? <X size={11} /> : <Clock size={11} />}
                      </span>
                      <span className="ev-skill">{item.skill}</span>
                      <span className="ev-score">
                        {item.old_score !== undefined && item.old_score !== null && item.new_score !== undefined && item.new_score !== null
                          ? `${item.old_score} → ${item.new_score}`
                          : '—'}
                      </span>
                      <span className="ev-reason" title={item.reason}>{item.reason}</span>
                    </li>
                  ))}
                </ul>
              </div>
            </>
          ) : null}
        </div>

        <div className="modal-footer">
          <button
            className="btn btn-secondary"
            type="button"
            onClick={handleCopy}
            disabled={running || !report}
          >
            <Copy size={14} /> {t('memory.evolution.copyReport')}
          </button>
          <button
            className="btn btn-secondary"
            type="button"
            onClick={handleExport}
            disabled={running || !report}
          >
            <Download size={14} /> {t('memory.evolution.exportMd')}
          </button>
          <button
            className="btn btn-secondary"
            type="button"
            onClick={() => handleStub(t('memory.evolution.rollback'))}
            disabled={running || !report}
          >
            <Undo2 size={14} /> {t('memory.evolution.rollback')}
          </button>
          <button
            className="btn btn-primary"
            type="button"
            onClick={onFinalize}
            disabled={running}
          >
            <Check size={14} /> {t('memory.evolution.finalize')}
          </button>
        </div>
      </div>
    </div>
  )
}

export default memo(EvolutionResultModal)
