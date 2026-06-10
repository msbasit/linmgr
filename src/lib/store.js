import { writable, derived } from "svelte/store";

export const partitions = writable([]);
export const selectedPartition = writable(null);
export const currentPath = writable("/");
export const files = writable([]);
export const selectedFiles = writable(new Set());
export const loading = writable(false);
export const error = writable(null);
export const statusMessage = writable("");
export const copyDest = writable("");

export const breadcrumbs = derived(currentPath, ($path) => {
  const parts = $path.split("/").filter(Boolean);
  const crumbs = [{ label: "/", path: "/" }];
  let acc = "";
  for (const p of parts) {
    acc += "/" + p;
    crumbs.push({ label: p, path: acc });
  }
  return crumbs;
});
