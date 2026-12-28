import { useEffect, useState } from "react";
import { getJson } from "../lib/api";

type Member = { id: string; name: string };

export function ScopePanel({ communityId }: { communityId: string }) {
  const [members, setMembers] = useState<Member[]>([]);

  useEffect(() => {
    getJson<Member[]>(`/communities/${communityId}/members`).then(setMembers);
  }, [communityId]);

  return (
    <ul>
      {members.map((m) => (
        <li key={m.id}>{m.name}</li>
      ))}
    </ul>
  );
}
