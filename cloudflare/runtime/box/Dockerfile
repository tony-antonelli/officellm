FROM node:22-slim
RUN apt-get update && apt-get install -y --no-install-recommends git ripgrep ca-certificates && rm -rf /var/lib/apt/lists/*
RUN npm install -g @anthropic-ai/claude-code@2.1.337
RUN useradd -m -u 1001 agent && mkdir -p /work && chown agent:agent /work
USER agent
WORKDIR /home/agent
COPY --chown=agent:agent server.mjs parser.mjs ./
ENV DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 DISABLE_TELEMETRY=1
EXPOSE 8080
CMD ["node", "server.mjs"]
