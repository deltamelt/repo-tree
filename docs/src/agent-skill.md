# Agent skill

[`skills/rt/SKILL.md`](https://github.com/deltamelt/repo-tree/blob/main/skills/rt/SKILL.md) is a skill for AI coding agents
(Claude Code, ...): it teaches them the `rt` commands, and to create their
workspaces with `rt workspace add` instead of anywhere they like. For Claude
Code, link it into your skills:

```sh
ln -s "$(rt resolve repo-tree)/skills/rt" ~/.claude/skills/rt
```
