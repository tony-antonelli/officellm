FROM node:22-slim
RUN apt-get update && apt-get install -y --no-install-recommends git ripgrep ca-certificates && rm -rf /var/lib/apt/lists/*
RUN npm install -g @anthropic-ai/claude-code@2.1.337
ADD https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%400.15.0/tectonic-0.15.0-x86_64-unknown-linux-musl.tar.gz /tmp/tectonic.tgz
RUN tar -xzf /tmp/tectonic.tgz -C /usr/local/bin tectonic && rm /tmp/tectonic.tgz && chmod 755 /usr/local/bin/tectonic
RUN useradd -m -u 1001 agent && mkdir -p /work && chown agent:agent /work
USER agent
WORKDIR /home/agent
COPY --chown=agent:agent warm.tex ./
RUN mkdir -p /tmp/warm && cp warm.tex /tmp/warm/ && cd /tmp/warm && tectonic -X compile warm.tex --outdir . && rm -rf /tmp/warm
COPY --chown=agent:agent server.mjs parser.mjs ./
ENV DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 DISABLE_TELEMETRY=1
EXPOSE 8080
CMD ["node", "server.mjs"]
