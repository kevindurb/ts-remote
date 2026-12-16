# Spec Delta

## Purpose

Defines how a release becomes something a person can install on each supported platform, and what friction that install honestly involves while releases remain unsigned.

## ADDED Requirements

### Requirement: A tag produces one artifact per platform

Pushing a version tag SHALL produce a Windows installer, a macOS disk image containing a universal application bundle, and a Flatpak bundle, all attached to the same GitHub release.

#### Scenario: Release run
- **WHEN** a version tag is pushed
- **THEN** the release job builds all three artifacts and attaches them with checksums

#### Scenario: One platform fails
- **WHEN** a platform build fails
- **THEN** the release is not published as complete and the failure is visible in the run summary

### Requirement: Unsigned install paths are documented, not hidden

Every artifact SHALL ship with the exact steps needed to install while unsigned, and the project MUST NOT describe those releases as verified or trusted. The macOS bundle SHALL be signed with a stable self-signed identity so that screen-recording and accessibility grants survive an upgrade.

#### Scenario: macOS install
- **WHEN** a user opens the downloaded disk image on a current macOS release
- **THEN** the documented steps bypass Gatekeeper and the app runs with the same permission grants as the previous version

#### Scenario: Windows install
- **WHEN** a user runs the installer on a machine that has never seen the app
- **THEN** the documented steps clear the SmartScreen warning and installation completes without administrator rights where the platform allows it

### Requirement: The Linux artifact is a sandboxed Flatpak

The Flatpak SHALL request only the permissions it needs, using desktop portals for capture and input, and MUST NOT request broad host filesystem access.

#### Scenario: Installation
- **WHEN** the user installs the bundle with `flatpak install --user`
- **THEN** the app launches, captures through the portal, and injects input through the portal without additional filesystem permissions

#### Scenario: Sandbox denial
- **WHEN** a feature needs a permission the manifest does not declare
- **THEN** the app reports the specific missing capability instead of failing opaquely

### Requirement: Upgrades are manual and lossless

The project SHALL NOT ship an auto-updater. The installed version MUST be visible in the status page, and replacing an artifact with a newer one MUST preserve configuration and platform permission grants.

#### Scenario: Manual upgrade
- **WHEN** the user installs a newer artifact over the existing installation
- **THEN** the version string changes, configuration is retained, and no permission is re-prompted on macOS

### Requirement: Builds are reproducible from the tag

CI SHALL build every artifact from the tagged commit on hosted runners, with signing material supplied only through CI secrets, and MUST NOT depend on locally built binaries or network-published dependencies of the project itself.

#### Scenario: Clean rebuild
- **WHEN** the release workflow is re-run for the same tag
- **THEN** it produces functionally equivalent artifacts without manual steps
