// Props such as `ctx`, `deps` and `session` are fixed for a component's lifetime by contract (a widget gets one ctx
// when it mounts), so reading them once is intended. Silence only that warning; everything else stays on.
export default {
  compilerOptions: {
    warningFilter: (w) => w.code !== 'state_referenced_locally'
  }
};