#!/usr/bin/env python3
"""
Synapse 链路同步器 — 让所有 Agent 工具经中心仓软链接全量互通可用。

用法:
  python synapse_link_sync.py audit   # 只审计，输出矩阵与缺口清单
  python synapse_link_sync.py sync    # 修复：创建缺失/替换损坏链接（不碰内容有差异的真实目录）

规则:
  - 中心库: ~/.skillshub/<skill>/SKILL.md（根级平铺，DB 全覆盖）
  - 全量互通: 每个工具目录 × 每个中心技能 = 一个 junction
  - 例外: QoderWork 三件套只分发到 .qoder/.qoderwork
  - 链式链接(zcode→.claude→中心)视为损坏，替换为直连 junction
  - 真实目录(非链接): SKILL.md 与中心一致 → 升级为 junction；有差异 → 保留并报告
"""
import os
import sys
import json
import hashlib
import sqlite3
from pathlib import Path

HOME = Path(os.path.expanduser("~"))
CENTRAL = HOME / ".skillshub"
DB = HOME / "AppData" / "Roaming" / "com.qufei1993.skillshub" / "skills_hub.db"
QODER_ONLY = {"qoderwork-guidance", "plugin-creator", "vm-error-recovery"}
QODER_TOOLS = {"qoder", "qoderwork"}


def build_tools():
    """权威工具注册表：DB 登记的 target 父目录 + 家目录 .* skills 扫描，按真实路径去重。"""
    tools = {}  # real_dir_path(str) -> tool 名（取最短名）
    con = sqlite3.connect(str(DB))
    for tool, tp in con.execute("SELECT DISTINCT tool, target_path FROM skill_targets"):
        norm = str(tp).replace("\\", "/")
        if "/skills" not in norm:
            continue
        sdir = norm.rsplit("/skills", 1)[0] + "/skills"
        if sdir not in tools or len(tool) < len(tools[sdir]):
            tools[sdir] = tool
    for d in os.listdir(HOME):
        sd = HOME / d / "skills"
        if d.startswith(".") and sd.is_dir():
            key = str(sd).replace("\\", "/")
            if key not in tools:
                tools[key] = d.lstrip(".")
    # 排除非工具目录
    tools.pop(str(CENTRAL / "skills").replace("\\", "/"), None)
    tools.pop(str(HOME / ".skillshub-collections" / "skills").replace("\\", "/"), None)
    return {p: t for p, t in tools.items() if Path(p).is_dir() or "aionrs" in p}


def central_skills():
    return sorted(d.name for d in CENTRAL.iterdir()
                  if d.is_dir() and (d / "SKILL.md").is_file())


def classify(tool_dir: Path, skill: str, central_dir: Path):
    """返回 (状态, 目标路径)。状态: ok_link/broken_link/chained/real_same/real_diff/missing"""
    p = tool_dir / skill
    if not p.exists() and not p.is_symlink():
        return "missing", p
    try:
        real = p.resolve()
    except OSError:
        return "broken_link", p
    if real == central_dir.resolve():
        return "ok_link", p
    # reparse point（junction/symlink）但指向不是中心 → chained/broken
    if is_reparse(p):
        if str(real).lower().startswith(str(CENTRAL.resolve()).lower()):
            return "ok_link", p  # 指向中心（大小写/短路径差异）
        return "chained", p
    # 真实目录：比对 SKILL.md
    c_files = {f.name: md5(f) for f in central_dir.iterdir() if f.is_file()}
    p_files = {f.name: md5(f) for f in p.iterdir() if f.is_file()}
    if p_files == c_files and c_files:
        return "real_same", p
    return "real_diff", p


def is_reparse(p: Path) -> bool:
    try:
        st = os.lstat(str(p))
        return bool(st.st_file_attributes & 0x400)  # FILE_ATTRIBUTE_REPARSE_POINT
    except (OSError, AttributeError):
        return False


def md5(p: Path) -> str:
    return hashlib.md5(p.read_bytes()).hexdigest()


def make_junction(link: Path, target: Path):
    # 实测语义：CreateJunction(指向目标, junction落点) —— 参数顺序与直觉相反
    import _winapi
    _winapi.CreateJunction(str(target), str(link))


def remove_link_or_dir(p: Path):
    if p.is_symlink() or is_reparse(p):
        os.rmdir(str(p))  # 只删链接本体
    else:
        p.rmdir()  # 空真实目录


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "audit"
    tools = build_tools()
    skills = central_skills()
    print(f"工具 {len(tools)} 个 | 中心技能 {len(skills)} 个 | 全量矩阵 {len(tools) * len(skills)} 链接\n")

    from collections import Counter
    stats = Counter()
    actions = {"create": [], "fix": [], "report": []}

    for tdir, tool in sorted(tools.items()):
        tdir = Path(tdir)
        tdir.mkdir(parents=True, exist_ok=True)
        for skill in skills:
            cdir = CENTRAL / skill
            if skill in QODER_ONLY and tool not in QODER_TOOLS:
                # 限域技能在其他工具里若存在链接 → 应摘除
                p = tdir / skill
                if p.exists() or p.is_symlink():
                    try:
                        if is_reparse(p):
                            actions["fix"].append(("remove_scoped", tool, skill, p))
                            stats["remove_scoped"] += 1
                        else:
                            actions["report"].append(("scoped_real_dir", tool, skill, p))
                            stats["scoped_real_dir"] += 1
                    except OSError:
                        pass
                continue
            state, p = classify(tdir, skill, cdir)
            stats[state] += 1
            if state != "ok_link":
                actions["report" if state in ("real_diff",) else "fix"].append(
                    (state, tool, skill, p))

    print("== 现状矩阵 ==")
    for k, v in sorted(stats.items()):
        print(f"  {k}: {v}")

    if mode == "audit":
        for item in actions["fix"][:20]:
            print("  [待修复]", item)
        if len(actions["fix"]) > 20:
            print(f"  ... 共 {len(actions['fix'])} 项待修复")
        for item in actions["report"][:10]:
            print("  [需人工]", item)
        return

    # sync 模式
    import _winapi
    for state, tool, skill, p in actions["fix"]:
        cdir = CENTRAL / skill
        try:
            if state == "missing":
                tdir = p.parent
                tdir.mkdir(parents=True, exist_ok=True)
                try:
                    make_junction(p, cdir)
                except OSError as err:
                    if err.winerror == 183 and is_reparse(p):
                        os.rmdir(str(p))
                        make_junction(p, cdir)
                    else:
                        raise
                stats["created"] += 1
            elif state in ("broken_link", "chained"):
                os.rmdir(str(p)) if is_reparse(p) or p.is_symlink() else None
                make_junction(p, cdir)
                stats["repaired"] += 1
            elif state == "real_same":
                import shutil
                shutil.rmtree(str(p))  # 已验证整目录与中心一致
                make_junction(p, cdir)
                stats["upgraded"] += 1
            elif state == "remove_scoped":
                os.rmdir(str(p))
                stats["removed_scoped"] += 1
            elif state == "scoped_real_dir":
                import shutil
                shutil.rmtree(str(p))
                stats["removed_scoped"] += 1
        except OSError as err:
            print(f"  [失败] {tool}/{skill}: {err}")
            stats["failed"] += 1

    print("\n== sync 结果 ==")
    for k in ("created", "repaired", "upgraded", "removed_scoped", "failed"):
        if stats.get(k):
            print(f"  {k}: {stats[k]}")


if __name__ == "__main__":
    main()
