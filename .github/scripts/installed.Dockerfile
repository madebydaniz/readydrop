FROM ubuntu:24.04
COPY delivery/*.deb /tmp/candidate.deb
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    /tmp/candidate.deb python3 xvfb xauth xdotool mesa-vulkan-drivers fonts-dejavu-core dbus-x11 desktop-file-utils \
    && desktop-file-validate /usr/share/applications/com.madebydaniz.readydrop.desktop \
    && dpkg-query -S /opt/readydrop/readydrop \
    && grep -Fx '[512x512/apps]' /usr/share/icons/hicolor/index.theme \
    && grep -Fx 'Icon=readydrop' /usr/share/applications/com.madebydaniz.readydrop.desktop \
    && test -s /usr/share/icons/hicolor/scalable/status/readydrop-symbolic.svg \
    && test -s /usr/share/icons/hicolor/512x512/apps/readydrop.png \
    && useradd --create-home qa
COPY qa /tmp/ReadyDropQA
USER qa
WORKDIR /home/qa
ENV XDG_RUNTIME_DIR=/home/qa/run LC_ALL=C.UTF-8
RUN mkdir -m700 "$XDG_RUNTIME_DIR"
CMD ["dbus-run-session", "--", "xvfb-run", "-a", "python3", "/tmp/ReadyDropQA/smoke.py", "/opt/readydrop", "--launch"]
