export type Scope = { communityIds: string[] };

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
