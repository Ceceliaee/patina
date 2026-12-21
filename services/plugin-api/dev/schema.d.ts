// Wrangler loads migration source as text in the one-off maintenance Worker.
declare module '*.sql' {
  const schema: string;
  export default schema;
}
