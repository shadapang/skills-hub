import { memo, useMemo, useState } from 'react'
import { MessageCircle } from 'lucide-react'
import type { TFunction } from 'i18next'
import type { ManagedSkill, OnboardingPlan, ToolOption } from './types'
import SkillCard from './SkillCard'

type GithubInfo = {
  label: string
  href: string
}

type SkillsListProps = {
  plan: OnboardingPlan | null
  visibleSkills: ManagedSkill[]
  installedTools: ToolOption[]
  loading: boolean
  bulkMode: boolean
  selectedSkillIds: string[]
  viewMode: 'list' | 'cards'
  qualityScoreBySkillId?: Record<string, number>
  getGithubInfo: (url: string | null | undefined) => GithubInfo | null
  getSkillSourceLabel: (skill: ManagedSkill) => string
  formatRelative: (ms: number | null | undefined) => string
  onReviewImport: () => void
  onUpdateSkill: (skill: ManagedSkill) => void
  onDeleteSkill: (skillId: string) => void
  onToggleSkillEnabled: (skill: ManagedSkill) => void
  onToggleTool: (skill: ManagedSkill, toolId: string) => void
  onOpenScope: (skill: ManagedSkill) => void
  onOpenDetail: (skill: ManagedSkill) => void
  onEditTags: (skill: ManagedSkill) => void
  onToggleBulkSelection: (skillId: string) => void
  getSkillScope: (skill: ManagedSkill) => 'global' | 'project'
  getSkillProjects: (skill: ManagedSkill) => string[]
  t: TFunction
}

type SortKey = 'updated' | 'name' | 'score'
type SortDir = 'asc' | 'desc'

const SkillsList = ({
  plan,
  visibleSkills,
  installedTools,
  loading,
  bulkMode,
  selectedSkillIds,
  viewMode,
  qualityScoreBySkillId,
  getGithubInfo,
  getSkillSourceLabel,
  formatRelative,
  onReviewImport,
  onUpdateSkill,
  onDeleteSkill,
  onToggleSkillEnabled,
  onToggleTool,
  onOpenScope,
  onOpenDetail,
  onEditTags,
  onToggleBulkSelection,
  getSkillScope,
  getSkillProjects,
  t,
}: SkillsListProps) => {
  const selectedSkillSet = new Set(selectedSkillIds)
  const [sortKey, setSortKey] = useState<SortKey>('updated')
  const [sortDir, setSortDir] = useState<SortDir>('desc')

  const sortedSkills = useMemo(() => {
    const scoreFor = (name: string): number => qualityScoreBySkillId?.[name] ?? -1
    const dir = sortDir === 'asc' ? 1 : -1
    return [...visibleSkills].sort((a, b) => {
      if (sortKey === 'score') {
        const diff = scoreFor(a.name) - scoreFor(b.name)
        if (diff !== 0) return diff * dir
      }
      if (sortKey === 'name') {
        return a.name.localeCompare(b.name) * dir
      }
      // updated fallback
      return ((b.updated_at ?? 0) - (a.updated_at ?? 0)) * (sortKey === 'updated' ? 1 : dir)
    })
  }, [visibleSkills, qualityScoreBySkillId, sortKey, sortDir])

  const handleHeaderClick = (key: SortKey) => {
    if (sortKey === key) {
      setSortDir((d) => (d === 'asc' ? 'desc' : 'asc'))
    } else {
      setSortKey(key)
      setSortDir(key === 'updated' ? 'desc' : 'desc')
    }
  }

  const sortIndicator = (key: SortKey) => {
    if (sortKey !== key) return null
    return <span className="sort-arrow">{sortDir === 'asc' ? '▲' : '▼'}</span>
  }

  return (
    <div
      className="skills-list"
      role="region"
      tabIndex={0}
      aria-label={t('navMySkills')}
      onWheel={(event) => {
        if (event.deltaY === 0) return
        const list = event.currentTarget
        const previousScrollTop = list.scrollTop
        list.scrollTop += event.deltaY
        if (list.scrollTop !== previousScrollTop) event.preventDefault()
      }}
    >
      {plan && plan.total_skills_found > 0 ? (
        <div className="discovered-banner">
          <div className="banner-left">
            <div className="banner-icon">
              <MessageCircle size={18} />
            </div>
            <div className="banner-content">
              <div className="banner-title">{t('discoveredTitle')}</div>
              <div className="banner-subtitle">
                {t('discoveredCount', { count: plan.total_skills_found })}
              </div>
            </div>
          </div>
          <button
            className="btn btn-warning"
            type="button"
            onClick={onReviewImport}
            disabled={loading}
          >
            {t('reviewImport')}
          </button>
        </div>
      ) : null}

      {sortedSkills.length === 0 ? (
        <div className="empty">{t('skillsEmpty')}</div>
      ) : (
        <>
          {viewMode === 'list' ? (
            <div
              className="skills-list-header"
              role="row"
              aria-label={t('memory.evolution.scoreLabel')}
            >
              <div className="col-identity" role="columnheader">
                <button type="button" onClick={() => handleHeaderClick('name')}>
                  {t('allSkills')} {sortIndicator('name')}
                </button>
              </div>
              <div className="col-meta" role="columnheader">
                <button type="button" onClick={() => handleHeaderClick('updated')}>
                  {t('updatedAt')} {sortIndicator('updated')}
                </button>
              </div>
              <div className="col-score" role="columnheader">
                <button type="button" onClick={() => handleHeaderClick('score')}>
                  {t('memory.evolution.scoreLabel')} {sortIndicator('score')}
                </button>
              </div>
              <div className="col-toggle" />
              <div className="col-actions" role="columnheader" />
            </div>
          ) : null}
          <div className={`skills-table ${viewMode}-view`}>
            {sortedSkills.map((skill) => (
              <SkillCard
                key={skill.id}
                skill={skill}
                installedTools={installedTools}
                loading={loading}
                bulkMode={bulkMode}
                bulkSelected={selectedSkillSet.has(skill.id)}
                score={qualityScoreBySkillId?.[skill.name]}
                getGithubInfo={getGithubInfo}
                getSkillSourceLabel={getSkillSourceLabel}
                formatRelative={formatRelative}
                onUpdate={onUpdateSkill}
                onDelete={onDeleteSkill}
                onToggleEnabled={onToggleSkillEnabled}
                onToggleTool={onToggleTool}
                onOpenScope={onOpenScope}
                onOpenDetail={onOpenDetail}
                onEditTags={onEditTags}
                onToggleBulkSelection={onToggleBulkSelection}
                getSkillScope={getSkillScope}
                getSkillProjects={getSkillProjects}
                t={t}
              />
            ))}
          </div>
        </>
      )}
    </div>
  )
}

export default memo(SkillsList)
