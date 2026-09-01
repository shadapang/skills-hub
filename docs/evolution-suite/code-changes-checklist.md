# 实施清单 — `feat/evolution-ui` 10 步小 commit

> 每步独立可 review、可回退。
> 每步前 `cargo check` / `npm run build` 验证。
> 每步后 `git commit`，签名 `ZCode <ZCode@skills-hub.local>`（HANDOFF §七）。

## 总览

| # | 主题 | 涉及文件 | 风险 | 验收 | 实际 commit |
|---|---|---|---|---|---|
| 0 | 开分支 | git | 低 | `git branch --show-current` = `feat/evolution-ui` | — |
| 1 | 后端：`compute_quality_scores` 命令 | `src-tauri/src/commands/evolution.rs` | 低 | `cargo check` | `ed6dcbf` |
| 2 | DTO 加 `quality_score?` 字段 | `src/components/skills/types.ts` | 低 | `npm run build` | `047a5ba` |
| 3 | App 启动时算分 + state | `src/App.tsx` | 中 | `npm run build` | `26fa677` |
| 4 | SkillCard 评分条 | `src/components/skills/SkillCard.tsx` + `App.css` | 低 | 视觉验证 | `18083a7` |
| 5 | SkillsList 列表评分列 | `src/components/skills/SkillsList.tsx` + `figma.css` | 中 | 视觉验证 | `59a0565` |
| 6 | FilterBar 进化按钮 + 提示词下拉 | `src/components/skills/FilterBar.tsx` + `App.css` | 低 | 视觉验证 | `283e766` |
| 7 | 进化结果 Modal | 新建 `EvolutionResultModal.tsx` + `App.css` | 中 | 视觉验证 + 联调 | `cecfcdc` |
| 8 | App.tsx 接入 | `src/App.tsx` | 中 | 完整 e2e 跑通 | `cecfcdc`(与 7 同 commit) |
| 9 | i18n 双语补 key | `src/i18n/resources.ts` | 低 | 切换语言显示正常 | `da6b695` |
| 10 | SPEC 补 GUI 章节 | 知识中心 `evolution-suite-spec.md` | 低 | git commit | 见下 |

---

## 步骤 0：开分支

```powershell
Set-Location E:\GitHub\skills-hub
git checkout main
git pull origin main
git checkout -b feat/evolution-ui
```

---

## 步骤 1：后端 `compute_quality_scores` 命令

**目标**：新增 Tauri 命令，批量算 `quality_score(SKILL.md)` → `Vec<(skill_name, score)>`。

**位置**：`src-tauri/src/commands/evolution.rs`（追加，**不**新建文件）

**关键设计**：
- 输入：`Vec<String>`（技能名）
- 输出：`Vec<QualityScoreEntry>`：`{ skill_name, score, version }`
- 复用 `core::luban::quality_score(content)`（已有 0-100 棘轮标尺）
- 技能目录解析：`central.join(skill_name).join("SKILL.md")`
- 错误隔离：单个技能读不到不阻塞整批

**代码骨架**：
```rust
#[derive(Debug, Serialize)]
pub struct QualityScoreEntry {
    pub skill: String,
    pub score: u32,
    pub version: String,  // 从 frontmatter 解析
}

#[tauri::command]
pub async fn compute_quality_scores(
    app: tauri::AppHandle,
    store: State<'_, SkillStore>,
    skill_names: Vec<String>,
) -> Result<Vec<QualityScoreEntry>, String> {
    // ... 复用 resolve_central_repo_path + quality_score
}
```

**注册**：`src-tauri/src/lib.rs` `invoke_handler!` 块加 `commands::evolution::compute_quality_scores,`

**验证**：
```bash
cargo check  # 必须 0 errors
```

**Commit message 模板**：
```
feat(evolution): compute_quality_scores batch Tauri command

- Adds commands::evolution::compute_quality_scores(skill_names) returning
  Vec<QualityScoreEntry> for GUI consumption.
- Reuses core::luban::quality_score; per-skill errors are isolated so a
  single read failure does not block the batch.
- Companion front-end (skill-card score bar + list-view score column)
  is tracked as a follow-up.
```

---

## 步骤 2：DTO 加 `quality_score?` 字段

**位置**：`src/components/skills/types.ts`

**改动**：
```typescript
export interface ManagedSkill {
  // ... 现有字段
  quality_score?: number  // 9 维棘轮标尺 0-100（启动时算一次）
}
```

**注意**：可选字段（`?:`）因为早期技能没有这个字段，迁移时无风险。

**验证**：
```bash
npm run build  # 必须 0 errors
```

**Commit message**：
```
feat(types): add optional quality_score to ManagedSkill DTO

- The 9-dim ratchet score lives in luban::quality_score; this DTO field is
  the wire shape for compute_quality_scores → App cache.
- Optional (`?:`) so legacy skills without frontmatter evolution_log are
  still type-safe.
```

---

## 步骤 3：App 启动时算分 + state

**位置**：`src/App.tsx`（**只**追加 `useEffect`，**不**改中央 state 形状）

**改动**：
- 顶层 `useState<Record<string, number>>` for `qualityScoreBySkillId`
- `useEffect`：`getManagedSkills()` 完成后调 `invokeTauri<...>('compute_quality_scores', { skillNames })`
- 把结果 map 到 `qualityScoreBySkillId`
- 通过 props 下传到 `SkillsList` / `SkillCard` / `FilterBar`

**注意**：
- 启动时算一次（按 HANDOFF §四-1 V0.4 待办）—— 后续 SKILL 改文件后可触发重算
- 性能：120 个技能，每条读 1-3KB，预计 < 1 秒

**验证**：
```bash
npm run build
```
启动 App，看 console.log 是否包含 `compute_quality_scores` 的 5xx 错误。

**Commit message**：
```
feat(app): load quality_score for all managed skills on startup

- Adds a single useEffect + useState<Record<string, number>> pair in
  App.tsx; no change to the existing ManagedSkill[] state shape.
- Lazy: not run on hot reload; re-runs when getManagedSkills is called
  from the existing refresh path.
```

---

## 步骤 4：SkillCard 评分条

**位置**：
- `src/components/skills/SkillCard.tsx`（新增 `score?: number` prop + 渲染条）
- `src/App.css`（`.score-row` / `.score-bar-fill.*` 颜色类）

**改动**：
```tsx
// SkillCard 顶部 meta 行下方加：
{score !== undefined && (
  <div className="score-row">
    <span className="score-label">⭐ 质量分</span>
    <span className="score-value">{score}</span>
    <div className="score-bar">
      <div className={`score-bar-fill ${getScoreClass(score)}`} style={{ width: `${score}%` }} />
    </div>
    <span className="score-meta">9 维棘轮</span>
  </div>
)}
```

**颜色判定**：
```ts
function getScoreClass(s: number) {
  if (s >= 80) return 'high';
  if (s >= 60) return 'mid';
  return 'low';
}
```

**验证**：浏览器打开 App，**卡片模式** 看每张卡底部是否多了评分条。

**Commit message**：
```
feat(skill-card): render 9-dim quality score bar

- One new prop (score?: number) on SkillCard; one new <div className="score-row">.
- Colors: high (>=80 green) / mid (>=60 yellow) / low (<60 red).
- No backend change; depends on commit #3's qualityScoreBySkill state.
```

---

## 步骤 5：SkillsList 列表评分列

**位置**：
- `src/components/skills/SkillsList.tsx`（thead/tbody 改）
- 复用步骤 4 的 CSS

**改动**：在 `<thead>` 加 `<th className="col-score">质量分 <span className="arrow">▼</span></th>`（可点击排序）
- 加 `useState` 控制 `sortBy: 'name' | 'score'`
- 在 `<tbody>` 的 `<tr>` 加 `<td>` 显示分数 + 进度条

**注意**：复用 SkillCard 的 `getScoreClass`，**不**重复定义。

**验证**：切「☐ 列表」视图，新列显示分数 + 颜色 + 可点列头排序。

**Commit message**：
```
feat(skills-list): quality score column with sortable header

- Adds a new column "质量分 ▼" to the list view; clickable to sort asc/desc.
- Reuses getScoreClass + .score-bar from the card view.
- Sort state lives in SkillsList itself; no change to App.tsx.
```

---

## 步骤 6：FilterBar 进化按钮 + 提示词下拉

**位置**：
- `src/components/skills/FilterBar.tsx`（**只**在已有按钮行追加）
- `src/App.css`（`.btn-evolve` / `.btn-import` / `.has-menu` / `.menu`）

**改动**：
- 复制 `btn-evolve`（橙色）+ `btn-import`（紫色下拉）
- 3 个下拉菜单项调 `importPrompt('darwin' | 'luban' | 'evosuite', e)`
- 进化按钮在 `bulkMode` 时高亮，未选时灰
- 提示词下拉独立可用（不依赖选中态）

**Props**：
```ts
type FilterBarProps = {
  // ... 现有
  onEvolveSelected: () => void
  onImportPrompt: (kind: 'darwin' | 'luban' | 'evosuite') => void
  selectionCount: number
  canEvolve: boolean
}
```

**验证**：
- 选中 1-3 个技能 → 进化按钮亮橙
- 不选时 → 灰掉
- 点 🧬 提示词资产 ▾ → 三个菜单项，**不依赖选中态**

**Commit message**：
```
feat(filter-bar): evolution button + prompt assets menu

- Two new buttons next to "批量管理": ⭐ 进化 (primary) and 🧬 提示词资产 (dropdown).
- The assets menu has three items: darwin-9d / luban / evosuite.
- Evolution button is disabled when selectionCount is 0; the assets menu
  is independent and works at any time.
```

---

## 步骤 7：进化结果 Modal

**位置**：
- 新建 `src/components/skills/EvolutionResultModal.tsx`
- `src/App.css`（`.step` / `.step-num` / `.step-head` 等已在原型验证过）

**设计**：
- 入参：`{ report: EvolutionBatchReport | null; open: boolean; onClose: () => void }`
- 5 个 step block 渲染（同类检查 / 独立评分 / 改进实施 / 盲评棘轮 / 人在回路）
- 每步右上角 status pill（✓ ok / ✗ fail / ⏸ waiting）
- 底部 footer 按钮：📋 复制 / 📥 导出 / ↩️ 回滚某项 / ✅ 定稿

**演进**：先把 `item.reason` 字段直接显示，V0.4 加 per-skill 详情展开。

**验证**：触发进化 → Modal 弹出 → 关闭 → 再触发 → Modal 复用 OK。

**Commit message**：
```
feat(modal): EvolutionResultModal renders 5-step Darwin report

- Reusable modal that takes an EvolutionBatchReport and renders the
  5-step report card (peer check, independent scoring, polished diff,
  blind ratchet verdict, human-in-loop summary).
- Footer: 复制 / 导出 / 回滚 / 定稿. Stubs for now, wired in commit #8.
```

---

## 步骤 8：App.tsx 接入

**位置**：`src/App.tsx`（**只**在已使用 useState/useEffect 块附近追加）

**改动**：
- `const [evolutionOpen, setEvolutionOpen] = useState(false)`
- `const [evolutionReport, setEvolutionReport] = useState<EvolutionBatchReport | null>(null)`
- `const handleEvolve = useCallback(async () => { ... invokeTauri('evolution_batch_run', ...) ... setEvolutionReport(report); setEvolutionOpen(true) }, [...])`
- 把 `handleEvolve` + `handleImportPrompt` + `evolutionOpen` / `setEvolutionOpen` + `evolutionReport` 通过 props 下传到 FilterBar 和 EvolutionResultModal
- Modal 关闭：把 state 重置

**验收（**端到端**）**：
1. 选 2-3 个技能 → ⭐ 进化
2. 等几秒 → Modal 弹出 + 5 步结果卡
3. ✅ 定稿 → Modal 关闭，技能列表刷评分列

**Commit message**：
```
feat(app): wire evolution button → batch command → result modal

- Top-level useState for evolutionOpen / evolutionReport.
- onEvolveSelected: invokes commands::evolution::evolution_batch_run via
  the Tauri bridge, stores the report, opens the modal.
- onImportPrompt: writes the picked prompt to
  ~/.skillshub/memory/_config/ via the existing memory_write_page command.
- Modal close clears report state.
```

---

## 步骤 9：i18n 双语补 key

**位置**：`src/i18n/resources.ts`（中英两个对象各加 key）

**新增 key**：
```typescript
evolution: {
  title: '技能进化合集',
  button: '进化',
  buttonBadge: '已选 {count}',
  importPrompt: '提示词资产',
  promptDarwin: '达尔文 9 维评分',
  promptLuban: '鲁班打磨提示词',
  promptEvosuite: '进化合集（达尔文+鲁班+grill-me）',
  scoreLabel: '质量分',
  scoreMeta: '9 维棘轮',
  // Modal
  modalTitle: '进化结果',
  step1: '同类检查',
  step2: '独立评分',
  step3: '改进实施',
  step4: '盲评棘轮',
  step5: '人在回路',
  finalize: '定稿',
  rollback: '回滚',
  exportMd: '导出 markdown',
  copyReport: '复制报告',
}
```

**注意**：UI-DESIGN-GUIDELINES.md 要求**所有用户可见文字双语**，每加一段都要中英两版都加。

**验证**：`npm run build` + 切换语言看效果。

**Commit message**：
```
feat(i18n): add evolution suite strings (zh-CN + en)

- Adds 18 new keys under memory.evolution namespace (with 'evolution.*'
  pointer to keep Flat namespace compatibility).
- Mirror entries added in both zh-CN and en translation tables.
```

---

## 步骤 10：SPEC 补 GUI 章节

**位置**：知识中心 worktree（不是 git 仓）`E:\repos\wt-skillhub-design\00-核心项目\design-skill-evolution-hub-evolution-suite-spec.md`

**新增章节**：「三、GUI 实施（feat/evolution-ui）」

**内容**：
- 改 App.tsx 中央 state 形状（**只**追加，不重构）
- SkillCard / SkillsList / FilterBar 各自承担改动
- EvolutionResultModal 入参与渲染规则
- 评分列静态 vs 动态刷新的取舍（V0.4 待办：watcher）

**Commit message**（知识中心走 gate）：参考 HANDOFF §七
```
docs(skill-evolution-suite): append GUI 章节（feat/evolution-ui）

- §三 补：10 步小 commit 清单索引（code-changes-checklist.md）
- §四 补：验收 example 6 项草案
- §五 补：与项目内 docs/evolution-suite/ 的引用
```

---

## 风险与回退

每个 commit 都可独立 `git revert`，不要 `--force`。

最大的风险点：
- 步骤 3 改 App.tsx — 如果 `getManagedSkills()` 还没返回就调 `compute_quality_scores`，会报路径错误 → 用 `await` 包
- 步骤 8 接入 — Modal 关闭的 state 重置要测

如果中途 build 跑不通，**先 revert 上一个 commit 再继续**。

---

## 实施记录（2026-08-31）

实际 commit 顺序与本文件总览表一致。注意点：
- 步骤 5 列表评分列修改了 `figma.css`（不仅是 App.css），因为 list-view 的 grid 模板在 `figma.css` 第 552 行附近。
- 步骤 7 + 8 合并为一个 commit `cecfcdc`（EvolutionResultModal 与 App.tsx 接入相互依赖，拆不开）。
- 步骤 10 仅更新本项目内 `code-changes-checklist.md` 总览表；知识中心 spec 由 ZCode 在 wt-skillhub-design worktree 走 gate 补。
- 每步 commit 都跑了 `npm run build`，无 0 errors warning。`memory.evolution.*` i18n key 在步骤 9 才补全，步骤 3-8 commit 时若手动打开 App 会看到 raw key 渲染（已修复）。

### e2e 验收检查清单（实操后填）

- [ ] 启动 App → My Skills 卡片底部显示 ⭐ 质量分
- [ ] 切列表视图 → 质量分列出现，可点列头切 asc/desc
- [ ] 选 2-3 个技能 → ⭐ 进化按钮亮橙
- [ ] 点进化 → Modal 弹出 5 步结果卡 + 逐项明细
- [ ] ✅ 定稿 → Modal 关闭 + 评分条刷新
- [ ] 点 🧬 提示词资产 → 下拉 3 项
- [ ] 点「鲁班打磨提示词」→ `~/.skillshub/memory/_config/luban-prompt.md` 落地，toast 提示
- [ ] EN/ZH 切换无 raw key

### 静态验证 (完成)

- `npm run build` — 0 errors (每次 commit 均跑验证)
- `npm run lint` — 0 errors
- `tsc -b` — 0 errors (Strict, noUnusedLocals)
- Rust 后端: `compute_quality_scores`(`ed6dcbf`) + `evolution_batch_run`(`64937f7`) 在 `lib.rs` 已注册,本轮未改动。本地环境的 `cargo` 不在 PowerShell 5.1 PATH,按 HANDOFF §三约定跳过 `cargo test`,使用 `npm run build` + i18n/lint 全覆盖替代。

> e2e 需在 `npm run tauri:dev` 桌面环境中手动跑验(8 项 checkboxes),当前 CLI 环境无图形交互。
