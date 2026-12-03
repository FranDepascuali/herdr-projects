# A pool of slots

**A repo's tasks can work in checkouts made once, instead of a fresh worktree each.** A repo whose tasks each need a
long install or a native build (a `pnpm install`, an iOS dev client, a simulator of its own) can keep a few prepared
checkouts, the slots, and say so in `workspace.pool`. A task then takes a free slot, works there on its own branch,
and gives the slot back when it ends. Nothing is installed or built again, and no worktree full of `node_modules` is
left behind.

## Turning it on

The slots are worktrees of the repo (`git worktree add ~/work/app-1`, and so on), so their branches are the repo's.
Prepare each once: install, build, pin what must differ per slot (a port), and mark those files skip-worktree
(`git update-index --skip-worktree apps/web/package.json`). Then, for that repo:

```sh
herdr-projects set workspace.pool "~/work/app-{1..6}" --repo app
```

`~` is your home folder and `{1..6}` names six folders, taken in that order. A list works too:
`"~/work/app-1, ~/work/app-3"`. A slot's number is the number its folder's name ends in (`~/work/app-3` is slot 3),
so it matches the simulator or port named after it; where the names do not each end in a number of their own, it is
the slot's place in the pool (1 for the first). `herdr-projects unset workspace.pool --repo app` turns it off: tasks get fresh worktrees
again, as without a pool.

Optional, for the same repo:

- `workspace.setup`: run in the slot each time a task's branch is checked out there, before the agent starts. It gets
  `HERDR_PROJECTS_SLOT` (the slot's number) and `HERDR_PROJECTS_BRANCH` beside the usual
  `HERDR_PROJECTS_ID`, `HERDR_PROJECTS_WORKTREE` and `HERDR_PROJECTS_REPO`. A slot script of your own fits here:
  `~/work/app-slot switch $HERDR_PROJECTS_SLOT $HERDR_PROJECTS_BRANCH` (an install when the lock file changed).
- `workspace.teardown`: run in the slot before it is given back, with the same variables.
- `workspace.poolFull`: `wait` (the default) or `worktree`. See below.

## Taking a slot

When a task's turn comes in the queue (`board.agents` has a place for it), it takes the first free slot. A slot is free
when:

- no task holds it (an archived one with unsaved work in its slot still does);
- it is there and is a worktree of the repo, not the repo's own checkout;
- it has no uncommitted change to a tracked file, and no merge or rebase under way. Pinned files (skip-worktree) are
  not changes.

Slots are handed out under the same lock as `board.agents`' places, so two starts never take one slot. A slot that
cannot be used is passed over and named. The task's branch is then checked out in the slot: a new one from
`workspace.from` as ever, or, for a task started again after its slot went back, its own branch as it stands.

**Pinned files survive every checkout.** Before the switch each skip-worktree file is put back to its committed
version. After it, the slot's own change is carried onto the new commit's version with a three-way merge
(`git merge-file`), and the file is marked skip-worktree again. Where the branch changed the very lines the slot pins,
the slot's file is kept exactly as it was, and the task records the file (`pinsKept`).
The same holds for the board's update of the task's branch (its merge or rebase of main), in a slot or in any worktree
whose files are marked skip-worktree or assume-unchanged (a post-checkout hook shifting ports, say): each keeps its
local change and its mark, and main's change to it is taken in.

The agent is told which slot it works in, that the slot is used by other tasks after it, and to keep its installs,
build output and pinned files as they are.

## When every slot is held

The task waits in the queue, and says so: `waiting for a free slot of app` on its row, in `list` and in `details`
(with the slots it could not use and why). `show <id>` says `Waits for a free slot of app`. It starts by itself as
soon as a slot goes back. Tasks of other repos are not held up behind it.

With `workspace.poolFull worktree` it does not wait: it works in a fresh worktree, as without a pool.

## Which slot a task holds

`list` puts `[slot 3]` after the title, `details` has `slot` (its number, folder and `slot 3 (~/work/app-3)`),
`show <id>` says `Holds slot 3 (~/work/app-3)`, and the task panel's Worktree line reads `slot 3 · ~/work/app-3`.

## Giving it back

Where a worktree would be removed, a slot is given back instead: when the task is done (merged, or ended with nothing
to land), cleared, or archived.

1. `workspace.teardown` runs in it, and what the task left running from it (a dev server its agent started) is ended.
2. It is detached at the latest commit of the branch the task lands on, fetched first: `origin/main` for a task with a
   pull request, your checkout's commit otherwise. Pinned files are carried over as above.
3. Nothing is deleted: no `git clean`, so `node_modules` and build output stay. The task's branch is deleted when it
   was merged, as ever.

A slot with uncommitted changes is not given back: the task keeps it, and its line says so, so no work is ever lost.
Commit, stash or discard the change, then archive or clear the task. With `workspace.cleanup` off a done task keeps
its slot until it is archived. A stopped task keeps its slot too: its agent's space is still open in it, and a reply
goes on there.

The sweep and the doctor never touch a slot: its build output is never removed as old, and a slot is never offered for
removal as a leftover worktree.

## Which tasks use it

Every task of the repo that would get a fresh worktree takes a slot instead: work, research-only and chat-only tasks
alike, since each of them starts in a worktree of its own. Two exceptions:

- A task that still has a worktree of its own (started before the pool was set) keeps it.
- The attempts of a task done several times at once (`attempts.by`) work in fresh worktrees: they are tabs of their
  task's one space, side by side.
