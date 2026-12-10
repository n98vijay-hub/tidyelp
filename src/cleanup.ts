// The user's choices on the Free up space card: which copy of each duplicate
// to keep, and which files to send to the Trash. The backend enforces the
// same rule (never trash every copy); this keeps the screen honest about it.
import type { SpaceView } from "./api";

export type Choice = {
  /** Group number to the ID of the copy being kept. */
  keep: Record<number, number>;
  /** IDs ticked for the Trash. */
  trash: Set<number>;
};

export function initialChoice(view: SpaceView): Choice {
  const keep: Record<number, number> = {};
  for (const g of view.duplicates) keep[g.group] = g.copies[0].id;
  return { keep, trash: new Set() };
}

/** Ticks or unticks one file. The kept copy of a group can't be ticked. */
export function toggle(c: Choice, id: number): Choice {
  if (Object.values(c.keep).includes(id)) return c;
  const trash = new Set(c.trash);
  if (trash.has(id)) trash.delete(id);
  else trash.add(id);
  return { ...c, trash };
}

/** Chooses which copy of a group to keep, and unticks it. */
export function keepCopy(c: Choice, group: number, id: number): Choice {
  const trash = new Set(c.trash);
  trash.delete(id);
  return { keep: { ...c.keep, [group]: id }, trash };
}

/** Ticks every extra copy and every old installer (not large files). */
export function selectSuggested(c: Choice, view: SpaceView): Choice {
  const trash = new Set(c.trash);
  for (const g of view.duplicates) for (const f of g.copies) if (f.id !== c.keep[g.group]) trash.add(f.id);
  for (const f of view.old_installers) trash.add(f.id);
  return { ...c, trash };
}

/** Bytes the ticked files take up. */
export function selectedBytes(c: Choice, view: SpaceView): number {
  const all = [...view.duplicates.flatMap((g) => g.copies), ...view.old_installers, ...view.large_files];
  const seen = new Set<number>();
  return all.reduce((n, f) => (c.trash.has(f.id) && !seen.has(f.id) && seen.add(f.id) ? n + f.size : n), 0);
}

/** Removes files that are gone from the view after a cleanup. */
export function withoutTrashed(view: SpaceView, gone: Set<number>): SpaceView {
  const left = (fs: { id: number }[]) => fs.filter((f) => !gone.has(f.id));
  return {
    ...view,
    duplicates: view.duplicates.map((g) => ({ ...g, copies: left(g.copies) as typeof g.copies })).filter((g) => g.copies.length > 1),
    old_installers: left(view.old_installers) as typeof view.old_installers,
    large_files: left(view.large_files) as typeof view.large_files,
  };
}
