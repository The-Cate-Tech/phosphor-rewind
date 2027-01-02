# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 Dennis Walter Godowsky
#
# RPM for RHEL 10 / Rocky 10 / AlmaLinux 10. Built offline from the vendored
# tarball, which carries this spec:
#   rpmbuild -ta phosphor-rewind-0.2.1-vendored.tar.gz
# A package names the computer that built it; this says none.
%global _buildhost localhost
%global debug_package %{nil}
# restic is carried; EPEL's own package must stay installable next to this one.
%global _build_id_links none
%global app_id io.github.the_cate_tech.PhosphorRewind
%global restic_version 0.19.1
# The window's libraries are recommended, not required: an update that broke the
# desktop must still be undoable from a text console, and a server has none.
%global __requires_exclude_from ^%{_libexecdir}/phosphor-rewind-window$

Name:           phosphor-rewind
Version:        0.2.1
Release:        1%{?dist}
Summary:        Undo updates, bring back settings, and back up your files, encrypted
# The first part is Rewind with its Rust crates (THIRD-PARTY.md), the second is restic
# with its Go modules (RESTIC-LICENSES.txt).
License:        GPL-3.0-or-later AND MIT AND (MIT OR Apache-2.0) AND Apache-2.0 AND (Unlicense OR MIT) AND Unicode-3.0 AND BSD-2-Clause AND BSD-3-Clause AND MPL-2.0
URL:            https://github.com/The-Cate-Tech/phosphor-rewind
Source0:        %{url}/releases/download/v%{version}/%{name}-%{version}-vendored.tar.gz

BuildRequires:  rust >= 1.92
BuildRequires:  cargo
BuildRequires:  gcc
BuildRequires:  make
BuildRequires:  golang >= 1.25.8
BuildRequires:  pkgconfig(sqlite3)
BuildRequires:  pkgconfig(gtk4) >= 4.14
BuildRequires:  pkgconfig(libadwaita-1) >= 1.5
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib
BuildRequires:  systemd-rpm-macros

Provides:       bundled(restic) = %{restic_version}

Requires:       hicolor-icon-theme
Requires:       dnf
# dnf download, and the list of kept packages
Requires:       dnf-plugins-core
Requires:       createrepo_c
Requires:       polkit
Requires:       systemd
# lsblk; secret-tool; gdbus; ssh for a NAS; visudo before an old sudoers goes back
Requires:       util-linux
Requires:       libsecret
Requires:       glib2
Requires:       openssh-clients
Requires:       sudo
Recommends:     gtk4 >= 4.14
Recommends:     libadwaita >= 1.5
# GTK stops at start without it and doesn't ask for it.
Recommends:     libglvnd-gles
Recommends:     gnome-keyring

%description
Shows every update as a line in time and takes a whole one back, on Rocky's
ordinary drive layout, without btrfs. Saves the system's settings before and
after each update, so a changed file can be read and put back. Backs up your
files, encrypted, to another drive or a NAS, and proves once a month that they
come back. Has a window and a terminal mode that works without a desktop. No
telemetry.

%prep
%autosetup

%build
make CARGO_FLAGS="--frozen --offline"
make restic

%install
%make_install PREFIX=%{_prefix}
install -dm755 %{buildroot}%{_sharedstatedir}/phosphor-rewind
cp third_party/restic/LICENSES-ALL.txt RESTIC-LICENSES.txt

%check
cargo test --release --frozen --offline --workspace
PHOSPHOR_REWIND_RESTIC=%{buildroot}%{_libexecdir}/phosphor-rewind/restic %{buildroot}%{_bindir}/phosphor-rewind --selftest
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
appstream-util validate-relax --nonet %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml

# rpm itself calls these around every transaction, so an update from GNOME Software, dnf
# or a single rpm file is all the same. They can't stop an update: the helper always
# answers "fine", and so does this line if the helper is gone.
%transfiletriggerun -- /usr /etc /boot /opt
%{_libexecdir}/phosphor-rewind-helper trigger before </dev/null || :

%transfiletriggerin -- /usr /etc /boot /opt
%{_libexecdir}/phosphor-rewind-helper trigger after </dev/null || :

%post
%systemd_post phosphor-rewind-keep.path phosphor-rewind-keep.timer
# So it also works before the next restart.
if [ $1 -eq 1 ] && [ -d /run/systemd/system ]; then
    systemctl start phosphor-rewind-keep.path phosphor-rewind-keep.timer >/dev/null 2>&1 || :
fi

# 0.1.0 had no units, and rpm only switches them on for a first install.
%triggerun -- phosphor-rewind < 0.2.0
systemctl --no-reload preset phosphor-rewind-keep.path phosphor-rewind-keep.timer >/dev/null 2>&1 || :
if [ -d /run/systemd/system ]; then
    systemctl daemon-reload >/dev/null 2>&1 || :
    systemctl start phosphor-rewind-keep.path phosphor-rewind-keep.timer >/dev/null 2>&1 || :
fi

%preun
%systemd_preun phosphor-rewind-keep.path phosphor-rewind-keep.timer

%postun
%systemd_postun phosphor-rewind-keep.path phosphor-rewind-keep.timer
# Kept packages can be gigabytes, and are of no use without Rewind.
if [ $1 -eq 0 ]; then
    rm -rf %{_sharedstatedir}/phosphor-rewind/packages %{_sharedstatedir}/phosphor-rewind/kept.json || :
fi

%files
%{_unitdir}/phosphor-rewind-keep.path
%{_unitdir}/phosphor-rewind-keep.timer
%{_unitdir}/phosphor-rewind-keep.service
%{_presetdir}/50-phosphor-rewind.preset
%license LICENSE THIRD-PARTY.md TRADEMARKS.md RESTIC-LICENSES.txt
%doc README.md CHANGELOG.md DECISIONS.md PRIVACY.md SECURITY.md
%{_bindir}/phosphor-rewind
%{_libexecdir}/phosphor-rewind-window
%{_libexecdir}/phosphor-rewind-helper
%dir %{_libexecdir}/phosphor-rewind
%{_libexecdir}/phosphor-rewind/restic
%{_datadir}/polkit-1/actions/%{app_id}.policy
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%dir %{_datadir}/phosphor
%dir %{_datadir}/phosphor/tools
%{_datadir}/phosphor/tools/phosphor-rewind.json
%{_mandir}/man1/phosphor-rewind.1*
%{_datadir}/icons/hicolor/*/apps/%{app_id}.*
%dir %{_sharedstatedir}/phosphor-rewind

%changelog
* Fri Jan 01 2027 Dennis Walter Godowsky - 0.2.1-1
- Check for updates gives a real answer
- Works on systems built from Rocky 10

* Tue Dec 29 2026 Dennis Walter Godowsky - 0.2.0-1
- Undo survives a point release: replaced packages are kept, and Rocky's archive is used
* Tue Dec 29 2026 Dennis Walter Godowsky - 0.1.0-1
- First release
