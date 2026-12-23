# Packages the static Linux binaries that the release workflow puts in dist/<architecture>/.
FROM alpine:3.22
ARG TARGETARCH
# git is for reading specifications as REVISION:PATH. The mounted repository usually belongs to
# another user, which git refuses unless told otherwise.
# curl and jq are for the comment on GitLab merge requests.
RUN apk add --no-cache git curl jq && git config --system --add safe.directory '*'
COPY dist/$TARGETARCH/specquake /usr/local/bin/specquake
COPY gitlab/compare.sh /usr/local/bin/specquake_gitlab
WORKDIR /work
ENTRYPOINT ["specquake"]
