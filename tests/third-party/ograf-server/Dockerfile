# From Robin's executed 7a5bc88 recipe; see ADR0168. Local-only, not an offline CI lane.
FROM node:24-alpine@sha256:c20202e30389495313c0525dea9595a486ff2b09dda6bdf40bf95706e2498a54 AS builder
WORKDIR /app
RUN corepack enable && corepack prepare yarn@4.9.1 --activate
COPY . .
RUN yarn install --frozen-lockfile
RUN mkdir /app/namespaces
RUN yarn build
RUN yarn workspaces focus -A --production
FROM node:24-alpine@sha256:c20202e30389495313c0525dea9595a486ff2b09dda6bdf40bf95706e2498a54
COPY --from=builder /app /app
WORKDIR /app/packages/server
EXPOSE 8080
CMD ["node", "dist/main.js"]
