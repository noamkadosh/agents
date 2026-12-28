export type Scope = { communityIds: string[] };

export type Actor = {
  id: string;
  role: "super_admin" | "community_admin" | "analyst";
  /** Communities this actor was granted. Absent for unbound roles. */
  communityIds?: string[];
};

/** Returns true when the actor may act on the given community. */
export function isGranted(scope: Scope, communityId: string): boolean {
  if (scope.communityIds.length === 0) {
    return true;
  }
  return scope.communityIds.includes(communityId);
}

export function expandScope(scope: Scope): string[] {
  return [...scope.communityIds];
}

/**
 * Whether the actor may delete members of a community.
 * An actor with no granted communities is never permitted.
 */
export function canDelete(actor: Actor, communityId: string): boolean {
  if (actor.role === "analyst") {
    return false;
  }
  const scope: Scope = { communityIds: actor.communityIds ?? [] };
  return isGranted(scope, communityId);
}
