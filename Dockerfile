# Packages the static Linux binaries that the release workflow puts in dist/<architecture>/.
FROM alpine:3.22
ARG TARGETARCH
# git is for reading specifications as REVISION:PATH. The mounted repository usually belongs to
# another user, which git refuses unless told otherwise.
RUN apk add --no-cache git && git config --system --add safe.directory '*'
COPY dist/$TARGETARCH/api_diff /usr/local/bin/api_diff
WORKDIR /work
ENTRYPOINT ["api_diff"]
