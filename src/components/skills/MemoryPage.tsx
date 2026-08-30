import { useCallback, useEffect, useState } from 'react'
import { Brain, FileText, Play, RefreshCw, Save } from 'lucide-react'

type InvokeTauri = <T>(command: string, args?: Record<string, unknown>) => Promise<T>

interface MemoryPageInfo {
  name: string
  path: string
  size: number
  exists: boolean
}

interface DiaryEntry {
  agent: string
  date: string
  path: string
  skills_used: string[]
  header_ok: boolean
}

interface MemoryStatusDto {
  initialized: boolean
  pages: MemoryPageInfo[]
  diary_count: number
  agent_count: number
  last_diary_date: string | null
  missing_diary_agents: string[]
}

interface EvaluationReportDto {
  date: string
  diary_files_scanned: number
  archive_lines_added: number
  profile_agents_added: string[]
  skipped_reason: string | null
}

interface ChainReportDto {
  t2: EvaluationReportDto
  factors: { evidence_rows: number; facets_total: number; active: number; provisional: number; forgotten: number } | null
  darwin_plan: { gene_id: string; plan_path: string } | null
  errors: string[]
}

interface FacetDto {
  class: string
  key: string
  value: string
  score: number
  state: string
  evidence_count: number
}

interface PolishReportDto {
  skill: string
  old_score: number
  new_score: number
  accepted: boolean
  backup: string | null
  reason: string
}

interface DiscoveryReportDto {
  total_imported: number
  manifest_path: string
  sources: { agent: string; found: number; imported: number; unchanged: number }[]
}

interface MemoryPageProps {
  invokeTauri: InvokeTauri
  t: (key: string) => string
}

export default function MemoryPage({ invokeTauri, t }: MemoryPageProps) {
  const [status, setStatus] = useState<MemoryStatusDto | null>(null)
  const [loading, setLoading] = useState(false)
  const [busy, setBusy] = useState('')
  const [editName, setEditName] = useState<string | null>(null)
  const [editContent, setEditContent] = useState('')
  const [diary, setDiary] = useState<DiaryEntry[]>([])
  const [diaryAgent, setDiaryAgent] = useState<string>('')
  const [report, setReport] = useState<ChainReportDto | null>(null)
  const [discovery, setDiscovery] = useState<DiscoveryReportDto | null>(null)
  const [polishSkill, setPolishSkill] = useState('')
  const [polishReport, setPolishReport] = useState<PolishReportDto | null>(null)
  const [facets, setFacets] = useState<FacetDto[]>([])
  const [error, setError] = useState('')

  const loadStatus = useCallback(async () => {
    setLoading(true)
    setError('')
    try {
      const s = await invokeTauri<MemoryStatusDto>('memory_status')
      setStatus(s)
      const d = await invokeTauri<DiaryEntry[]>('diary_list', {
        agent: diaryAgent || null,
        limit: 30,
      })
      setDiary(d)
      try {
        const f = await invokeTauri<FacetDto[]>('factors_list')
        setFacets(f)
      } catch {
        setFacets([])
      }
    } catch (err) {
      setError(String(err))
    } finally {
      setLoading(false)
    }
  }, [invokeTauri, diaryAgent])

  useEffect(() => {
    void loadStatus()
  }, [loadStatus])

  const handleInit = async () => {
    setBusy('init')
    setError('')
    try {
      await invokeTauri('memory_init', { force: false })
      await invokeTauri('diary_rescan')
      await loadStatus()
    } catch (err) {
      setError(String(err))
    } finally {
      setBusy('')
    }
  }

  const handleRunEvaluation = async () => {
    setBusy('eval')
    setError('')
    try {
      const r = await invokeTauri<ChainReportDto>('memory_run_evaluation_now')
      setReport(r)
      await loadStatus()
    } catch (err) {
      setError(String(err))
    } finally {
      setBusy('')
    }
  }

  const handleDiscover = async () => {
    setBusy('discover')
    setError('')
    try {
      const r = await invokeTauri<DiscoveryReportDto>('memory_discover_import')
      setDiscovery(r)
      await loadStatus()
    } catch (err) {
      setError(String(err))
    } finally {
      setBusy('')
    }
  }

  const handlePolish = async () => {
    const name = polishSkill.trim()
    if (!name) return
    setBusy('polish')
    setError('')
    try {
      const r = await invokeTauri<PolishReportDto>('luban_polish_skill', { skill: name })
      setPolishReport(r)
    } catch (err) {
      setError(String(err))
    } finally {
      setBusy('')
    }
  }

  const handleOpenPage = async (name: string) => {
    setError('')
    try {
      const content = await invokeTauri<string>('memory_read_page', { name })
      setEditName(name)
      setEditContent(content)
    } catch (err) {
      setError(String(err))
    }
  }

  const handleSavePage = async () => {
    if (!editName) return
    setBusy('save')
    setError('')
    try {
      await invokeTauri('memory_write_page', { name: editName, content: editContent })
      setEditName(null)
      setEditContent('')
      await loadStatus()
    } catch (err) {
      setError(String(err))
    } finally {
      setBusy('')
    }
  }

  const handleRescan = async () => {
    setBusy('rescan')
    setError('')
    try {
      await invokeTauri('diary_rescan')
      await loadStatus()
    } catch (err) {
      setError(String(err))
    } finally {
      setBusy('')
    }
  }

  return (
    <div className="memory-page">
      <div className="memory-header">
        <h2>
          <Brain size={20} /> {t('memory.title')}
        </h2>
        <div className="memory-actions">
          <button type="button" onClick={handleRunEvaluation} disabled={busy !== ''}>
            <Play size={14} /> {busy === 'eval' ? t('memory.running') : t('memory.runEvaluation')}
          </button>
          <button type="button" onClick={handleRescan} disabled={busy !== ''}>
            <RefreshCw size={14} /> {t('memory.rescan')}
          </button>
          <button type="button" onClick={handleDiscover} disabled={busy !== ''}>
            <Brain size={14} /> {busy === 'discover' ? t('memory.discovering') : t('memory.discover')}
          </button>
          <input
            type="text"
            placeholder={t('memory.polishSkillPlaceholder')}
            value={polishSkill}
            onChange={(event) => setPolishSkill(event.target.value)}
            style={{ padding: '6px 10px', borderRadius: 8, border: '1px solid var(--border-subtle)', background: 'var(--bg-app)', color: 'var(--text-secondary)', width: 200 }}
          />
          <button type="button" onClick={handlePolish} disabled={busy !== '' || !polishSkill.trim()}>
            {busy === 'polish' ? t('memory.polishing') : t('memory.polish')}
          </button>
        </div>
      </div>

      {error && <div className="memory-error">{error}</div>}

      {status && !status.initialized && (
        <div className="memory-init-card">
          <p>{t('memory.notInitialized')}</p>
          <button type="button" onClick={handleInit} disabled={busy !== ''}>
            {busy === 'init' ? t('memory.initializing') : t('memory.initialize')}
          </button>
        </div>
      )}

      {status && status.missing_diary_agents.length > 0 && (
        <div className="memory-warning">
          {t('memory.missingDiary')}：{status.missing_diary_agents.join('、')}
        </div>
      )}

      {report && (
        <div className="memory-report">
          {t('memory.lastEvaluation')} {report.t2.date} — {t('memory.scanned')}{' '}
          {report.t2.diary_files_scanned}，{t('memory.added')} {report.t2.archive_lines_added}
          {report.t2.skipped_reason ? `（${report.t2.skipped_reason}）` : ''}
          {report.factors &&
            `；${t('memory.factors')} ${report.factors.facets_total}（Active ${report.factors.active}）`}
          {report.darwin_plan && `；${t('memory.darwinPlan')}: ${report.darwin_plan.gene_id}`}
          {report.errors.length > 0 && `；⚠ ${report.errors.join(' / ')}`}
        </div>
      )}
      {polishReport && (
        <div className="memory-report">
          {t('memory.polishResult')}: {polishReport.skill} — {polishReport.old_score} →{' '}
          {polishReport.new_score}（{polishReport.accepted ? t('memory.polishAccepted') : t('memory.polishRejected')}
          {polishReport.backup ? `，${t('memory.polishBackup')}: ${polishReport.backup}` : ''}）
        </div>
      )}
      {discovery && (
        <div className="memory-report">
          {t('memory.discoverDone')} {discovery.total_imported} —{' '}
          {discovery.sources.map((s) => `${s.agent}+${s.imported}`).join('、')}
        </div>
      )}

      {status && (
        <div className="memory-grid">
          <section className="memory-pages">
            <h3>{t('memory.pages')}</h3>
            <ul>
              {status.pages.map((page) => (
                <li
                  key={page.name}
                  className={`${editName === page.name ? 'editing' : ''} ${page.exists ? '' : 'missing'}`}
                >
                  <button
                    type="button"
                    onClick={() => void handleOpenPage(page.name)}
                    disabled={!page.exists || busy !== ''}
                  >
                    <FileText size={14} />
                    <span>{page.name}</span>
                    <em>{page.exists ? `${Math.max(1, Math.round(page.size / 1024))} KB` : t('memory.pageMissing')}</em>
                  </button>
                </li>
              ))}
            </ul>
          </section>

          <section className="memory-diary">
            <h3>
              {t('memory.diary')}（{status.diary_count} / {t('memory.agents')} {status.agent_count}）
            </h3>
            <div className="memory-diary-filter">
              <input
                type="text"
                placeholder={t('memory.filterAgent')}
                value={diaryAgent}
                onChange={(event) => setDiaryAgent(event.target.value.trim())}
              />
            </div>
            <ul>
              {diary.map((entry) => (
                <li key={entry.path} title={entry.path}>
                  <span className="memory-diary-date">{entry.date}</span>
                  <span className="memory-diary-agent">{entry.agent}</span>
                  {entry.skills_used.length > 0 && (
                    <span className="memory-diary-skills">{entry.skills_used.join('、')}</span>
                  )}
                  {!entry.header_ok && <span className="memory-diary-bad">!</span>}
                </li>
              ))}
              {diary.length === 0 && <li className="memory-empty">{t('memory.noDiary')}</li>}
            </ul>
          </section>
        </div>
      )}

      {facets.length > 0 && (
        <section className="memory-factors">
          <h3>
            {t('memory.factorsTitle')}（{facets.length}）
          </h3>
          <table>
            <thead>
              <tr>
                <th>{t('memory.factorClass')}</th>
                <th>key</th>
                <th>{t('memory.factorValue')}</th>
                <th>{t('memory.factorState')}</th>
                <th>{t('memory.factorScore')}</th>
                <th>{t('memory.factorEvidence')}</th>
              </tr>
            </thead>
            <tbody>
              {facets.map((f) => (
                <tr key={f.class + '/' + f.key}>
                  <td>{f.class}</td>
                  <td>{f.key}</td>
                  <td className="memory-factor-value">{f.value}</td>
                  <td>
                    <span className={`memory-factor-state state-${f.state.toLowerCase()}`}>{f.state}</span>
                  </td>
                  <td>{f.score.toFixed(2)}</td>
                  <td>{f.evidence_count}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      )}
      {facets.length === 0 && status?.initialized && (
        <div className="memory-report">{t('memory.noFactors')}</div>
      )}

      {editName && (
        <div className="memory-editor-overlay" onClick={() => setEditName(null)}>
          <div className="memory-editor" onClick={(event) => event.stopPropagation()}>
            <div className="memory-editor-head">
              <strong>{editName}</strong>
              <div>
                <button type="button" onClick={handleSavePage} disabled={busy !== ''}>
                  <Save size={14} /> {busy === 'save' ? t('memory.saving') : t('memory.save')}
                </button>
                <button type="button" onClick={() => setEditName(null)}>
                  {t('memory.cancel')}
                </button>
              </div>
            </div>
            <textarea
              value={editContent}
              onChange={(event) => setEditContent(event.target.value)}
              spellCheck={false}
            />
          </div>
        </div>
      )}

      {loading && <div className="memory-loading">{t('memory.loading')}</div>}
    </div>
  )
}
