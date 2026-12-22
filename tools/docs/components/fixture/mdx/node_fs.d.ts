declare module "node:fs" {
  const fs: { writeFileSync: (path: string, data: string) => void };
  export default fs;
}
