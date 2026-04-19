import React from "react";

export function OptedIn() {
  "use memo";
  return <i>yes</i>;
}

export function Default() {
  return <i>not compiled in annotation mode</i>;
}
