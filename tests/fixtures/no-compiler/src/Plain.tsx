import React, { useMemo } from "react";

export function Plain({ n }: { n: number }) {
  const d = useMemo(() => n + 1, [n]);
  return <b>{d}</b>;
}
