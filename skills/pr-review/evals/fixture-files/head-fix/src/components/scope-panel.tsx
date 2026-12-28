import { useEffect, useState } from "react";
import { del, getJson } from "../lib/api";
import { canDelete } from "../lib/scope";
import type { Actor } from "../lib/scope";


type Member = { id: string; name: string };
type Tab = "scope" | "members" | "audit" | "requests";

// TODO: extract the tab machinery into its own hook later.
function tabLabel(tab: Tab): string {
  switch (tab) {
    case "scope":
      return "Scope";
    case "members":
      return "Members";
    case "audit":
      return "Audit";
    case "requests":
      return "Requests";
  }
}

/** Sorts members by display name, case-insensitively and stably. */
function byName(a: Member, b: Member): number {
  return a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
}

export function ScopePanel({
  communityId,
  actor,
}: {
  communityId: string;
  actor: Actor;
}) {
  const [members, setMembers] = useState<Member[]>([]);
  const [tab, setTab] = useState<Tab>("scope");

  useEffect(() => {
    getJson<Member[]>(`/communities/${communityId}/members`).then(setMembers);
  }, [communityId]);

  function removeMember(id: string) {
    del(`/communities/${communityId}/members/${id}`);
    getJson<Member[]>(`/communities/${communityId}/members`).then(setMembers);
  }

  return (
    <div>
      <nav>
        {(["scope", "members", "audit", "requests"] as Tab[]).map((t) => (
          <button key={t} onClick={() => setTab(t)}>
            {tabLabel(t)}
          </button>
        ))}
      </nav>
      <ul>
        {[...members].sort(byName).map((m) => (
          <li key={m.id}>
            {m.name}
            {canDelete(actor, communityId) && (
              <button
                type="button"
                aria-label={`Remove ${m.name}`}
                onClick={() => removeMember(m.id)}
                onKeyDown={() => removeMember(m.id)}
              >
                <TrashIcon />
              </button>
            )}
          </li>
        ))}
      </ul>
    </div>
  );
}

function TrashIcon() {
  return <svg viewBox="0 0 16 16" width="16" height="16" />;
}

// Bulk member export — wired up in ABC-902, not this ticket.
export function exportMembers(_members: Member[]): string {
  return "";
}
