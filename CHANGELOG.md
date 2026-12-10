# Changelog

## [0.33.0](https://github.com/pixelfactoryio/theway/compare/v0.32.1...v0.33.0) (2026-12-10)


### Features

* **cli:** print the locked commit and rules version in theway workflow ([#263](https://github.com/pixelfactoryio/theway/issues/263)) ([3c9bcac](https://github.com/pixelfactoryio/theway/commit/3c9bcac8d2cc8f2c4ed8e8706cc169b6c885eb3a))

## [0.32.1](https://github.com/pixelfactoryio/theway/compare/v0.32.0...v0.32.1) (2026-12-09)


### Bug Fixes

* **plugin:** name the script that runs agent steps theway-agents ([#259](https://github.com/pixelfactoryio/theway/issues/259)) ([6dcb3d0](https://github.com/pixelfactoryio/theway/commit/6dcb3d02c1b8eb7f42ece8d3b8a40a213a70466e))

## [0.32.0](https://github.com/pixelfactoryio/theway/compare/v0.31.0...v0.32.0) (2026-12-09)


### ⚠ BREAKING CHANGES

* **plugin:** `/theway:workflow --workflow <name>` becomes `/theway:workflow <name>`.

### Features

* **cli:** name a workflow of another repository by &lt;owner&gt;/&lt;repo&gt;/&lt;name&gt;@&lt;ref&gt; ([#254](https://github.com/pixelfactoryio/theway/issues/254)) ([bd4c38d](https://github.com/pixelfactoryio/theway/commit/bd4c38d81481b7e5fd1fea7fe6a81e36b063377c))
* **plugin:** take the workflow as the first argument of /theway:workflow ([#252](https://github.com/pixelfactoryio/theway/issues/252)) ([e9afd5f](https://github.com/pixelfactoryio/theway/commit/e9afd5fbbe8893b3882fd654943777fd6d69c84c))

## [0.31.0](https://github.com/pixelfactoryio/theway/compare/v0.30.0...v0.31.0) (2026-12-08)


### ⚠ BREAKING CHANGES

* **cli:** remove the change model and its subcommands ([#247](https://github.com/pixelfactoryio/theway/issues/247))
* **cli:** a workflow input that sets type and a workflow that sets default fail the check with the unknown-key line; theway workflow needs a name; the resolved document has no default and no input type.
* **dashboard:** remove the change screens and open on the workflows list ([#245](https://github.com/pixelfactoryio/theway/issues/245))
* **install:** install writes no file in the data home; the config, standards and context commands and install --standards are removed.
* **plugin:** /theway:engineering, /theway:list, /theway:archive and /theway:document are removed, /theway:workflow needs --workflow <name>, and theway authority no longer reads <home>/standards/authority.md.

### Features

* **cli:** remove the change model and its subcommands ([#247](https://github.com/pixelfactoryio/theway/issues/247)) ([124b03e](https://github.com/pixelfactoryio/theway/commit/124b03ea8eb53549e1e8948225ac333b38e66f45))
* **cli:** remove the input key type and the workflow key default ([#246](https://github.com/pixelfactoryio/theway/issues/246)) ([c1fca19](https://github.com/pixelfactoryio/theway/commit/c1fca19b15469ec040397189ecb4a61ceefea44d))
* **dashboard:** remove the change screens and open on the workflows list ([#245](https://github.com/pixelfactoryio/theway/issues/245)) ([f0291d3](https://github.com/pixelfactoryio/theway/commit/f0291d35d408489e817113449f7b2d76d8e31e89))
* **install:** create an empty data home and remove config, standards and context ([#244](https://github.com/pixelfactoryio/theway/issues/244)) ([fa15aa5](https://github.com/pixelfactoryio/theway/commit/fa15aa5e85f0ddafc48c53c8caa093d13c593639))
* **plugin:** keep /theway:workflow as the only command and build the authority text into the cli ([#243](https://github.com/pixelfactoryio/theway/issues/243)) ([0aa8755](https://github.com/pixelfactoryio/theway/commit/0aa8755ec172a5b25e5ee34d5aadc40c3abcf5ba))

## [0.30.0](https://github.com/pixelfactoryio/theway/compare/v0.29.0...v0.30.0) (2026-12-06)


### Features

* **cli:** add the workflow input keys pattern and each ([#233](https://github.com/pixelfactoryio/theway/issues/233)) ([53a6bb5](https://github.com/pixelfactoryio/theway/commit/53a6bb585f893b363ba414e5050150a2fb6540ea))
* **cli:** add theway lock and theway unlock ([#234](https://github.com/pixelfactoryio/theway/issues/234)) ([ab1f4d5](https://github.com/pixelfactoryio/theway/commit/ab1f4d54c1382e0850e2d8bb2ab22b14a06a3d30))
* **cli:** let a lock entry name a local folder in place of a commit ([#237](https://github.com/pixelfactoryio/theway/issues/237)) ([bbef5fa](https://github.com/pixelfactoryio/theway/commit/bbef5fa08d72991e0af8240ceef3d79eba80bbb0))
* **cli:** let a step and a fix use a prompt of another repository by ref ([#235](https://github.com/pixelfactoryio/theway/issues/235)) ([e5d888e](https://github.com/pixelfactoryio/theway/commit/e5d888e76b3742997181409db2f682dfbe53bc7d))
* **cli:** run a workflow of another repository by ref or through a local pointer ([#236](https://github.com/pixelfactoryio/theway/issues/236)) ([8598918](https://github.com/pixelfactoryio/theway/commit/8598918da49011f524c6c8042889a5f890efe011))
* **dashboard:** show remote steps, remote fixes and pointers in the workflow editor ([#238](https://github.com/pixelfactoryio/theway/issues/238)) ([a21f9e0](https://github.com/pixelfactoryio/theway/commit/a21f9e07361337df16407a964383616bff8b6589))
* **release:** ship glibc 2.17 linux builds beside the musl ones ([#242](https://github.com/pixelfactoryio/theway/issues/242)) ([e37aaad](https://github.com/pixelfactoryio/theway/commit/e37aaad51ecae3c56f37808dbd8f8b42d10cf455))


### Bug Fixes

* **cli:** serialize lock writes with a home file lock and fix the cache and input checks of remote uses ([#240](https://github.com/pixelfactoryio/theway/issues/240)) ([7e1e104](https://github.com/pixelfactoryio/theway/commit/7e1e10485f7339c4a125078fe94d5111df58ba13))
* **site:** centre the home page hero and set the install command in a window ([#230](https://github.com/pixelfactoryio/theway/issues/230)) ([6b203b3](https://github.com/pixelfactoryio/theway/commit/6b203b3ea291192fcb05e7502092af242e03e110))
* **site:** present the agents workflow's review as an example on the home page ([#231](https://github.com/pixelfactoryio/theway/issues/231)) ([86df7a6](https://github.com/pixelfactoryio/theway/commit/86df7a688c1c30c5cc847b8a64e1f84fad9dd116))
* **site:** set the home page's inline code on a surface and fix its contrast, measures and layout ([#227](https://github.com/pixelfactoryio/theway/issues/227)) ([ecfc18b](https://github.com/pixelfactoryio/theway/commit/ecfc18ba4cf07e157fcbf67879e527d8e9d37690))

## [0.29.0](https://github.com/pixelfactoryio/theway/compare/v0.28.2...v0.29.0) (2026-12-04)


### Features

* **dashboard:** follow, compare and keep files changed on disk ([#223](https://github.com/pixelfactoryio/theway/issues/223)) ([9d39bfc](https://github.com/pixelfactoryio/theway/commit/9d39bfc1f1ceaed835d6ecd8eba04931603ba0eb))
* **dashboard:** refetch the open views when files change on disk ([#222](https://github.com/pixelfactoryio/theway/issues/222)) ([9d52734](https://github.com/pixelfactoryio/theway/commit/9d527340058e8ecc1c8b59d105046004be1987d8))

## [0.28.2](https://github.com/pixelfactoryio/theway/compare/v0.28.1...v0.28.2) (2026-12-03)


### Bug Fixes

* **plugin:** name the install script in the update hint ([#218](https://github.com/pixelfactoryio/theway/issues/218)) ([d876bbe](https://github.com/pixelfactoryio/theway/commit/d876bbecbbb61618bcc2db8b091eef74ed741ee4))

## [0.28.1](https://github.com/pixelfactoryio/theway/compare/v0.28.0...v0.28.1) (2026-12-03)


### Bug Fixes

* **plugin:** name each install channel's update command in the update hints ([#214](https://github.com/pixelfactoryio/theway/issues/214)) ([4beabda](https://github.com/pixelfactoryio/theway/commit/4beabdadc224b0835f5f5fc6eb2bb0caf061f5f6))

## [0.28.0](https://github.com/pixelfactoryio/theway/compare/v0.27.2...v0.28.0) (2026-12-03)


### Features

* **ci:** build the six release binaries on pull requests and run the checks on macOS ([#205](https://github.com/pixelfactoryio/theway/issues/205)) ([7352394](https://github.com/pixelfactoryio/theway/commit/73523947bdb2c9068f5e9bcaece9062d9e075e11))
* **cli:** remove the typescript cli and server and document the install channels ([#208](https://github.com/pixelfactoryio/theway/issues/208)) ([23b9c5b](https://github.com/pixelfactoryio/theway/commit/23b9c5b21e094b41e5f4014c4412a18f2c3a8a74))
* **cli:** skip the binary copy under homebrew and npm and warn when the installed plugin is another version ([#206](https://github.com/pixelfactoryio/theway/issues/206)) ([45ba943](https://github.com/pixelfactoryio/theway/commit/45ba94318d32de459ffbf15aec74f2ba7be47592))
* **release:** publish the binaries as release assets, a homebrew formula and an npm package with a launcher ([#207](https://github.com/pixelfactoryio/theway/issues/207)) ([9a8273a](https://github.com/pixelfactoryio/theway/commit/9a8273a1fccd6e46e1246409662cab3940455bb2))


### Bug Fixes

* **cli:** skip npm's node_modules/.bin folders when checking the path order on every platform ([#211](https://github.com/pixelfactoryio/theway/issues/211)) ([79d4b57](https://github.com/pixelfactoryio/theway/commit/79d4b5767d8beb49df9478c3dc8b7b5c7418ba1b))

## [0.27.2](https://github.com/pixelfactoryio/theway/compare/v0.27.1...v0.27.2) (2026-12-02)


### Bug Fixes

* **dashboard:** rename an input's references with it ([#189](https://github.com/pixelfactoryio/theway/issues/189)) ([ae8facc](https://github.com/pixelfactoryio/theway/commit/ae8facc7b7cc5142b88eab84ce44775f6f2c9397))

## [0.27.1](https://github.com/pixelfactoryio/theway/compare/v0.27.0...v0.27.1) (2026-12-01)


### Bug Fixes

* **dashboard:** declare the canvas handles so its edges always draw ([#185](https://github.com/pixelfactoryio/theway/issues/185)) ([53ec724](https://github.com/pixelfactoryio/theway/commit/53ec72460e5f07d91d0b9891ba605f070568e771))

## [0.27.0](https://github.com/pixelfactoryio/theway/compare/v0.26.0...v0.27.0) (2026-11-30)


### Features

* **site:** redesign the site and docs in the dashboard's look ([#174](https://github.com/pixelfactoryio/theway/issues/174)) ([5b657f7](https://github.com/pixelfactoryio/theway/commit/5b657f79e06bc174bde0f9b5d1aec3dcd3f789ae))


### Bug Fixes

* name the current prompts in the install message and raise linked code contrast ([#181](https://github.com/pixelfactoryio/theway/issues/181)) ([9100970](https://github.com/pixelfactoryio/theway/commit/91009706255f7234a7a900c2cbe54de15c4575d1))
* **site:** align the docs chrome with the design record and correct the docs copy ([#178](https://github.com/pixelfactoryio/theway/issues/178)) ([4a97969](https://github.com/pixelfactoryio/theway/commit/4a979697e039ba9909769cd3ee2aa26d3e66611e))
* **site:** replace the slogan headline and remove repeated copy ([#179](https://github.com/pixelfactoryio/theway/issues/179)) ([b98f056](https://github.com/pixelfactoryio/theway/commit/b98f05659bc87c8dfb58cc201c3b53f16d94698a))

## [0.26.0](https://github.com/pixelfactoryio/theway/compare/v0.25.0...v0.26.0) (2026-11-26)


### Features

* **dashboard:** add copy buttons, copy toast and copy shortcuts ([#168](https://github.com/pixelfactoryio/theway/issues/168)) ([5002b19](https://github.com/pixelfactoryio/theway/commit/5002b193bbe2c3575f2fbd4808bba84afbcab5ee))
* **dashboard:** edit every file whole in a code editor ([#173](https://github.com/pixelfactoryio/theway/issues/173)) ([cc8f8ab](https://github.com/pixelfactoryio/theway/commit/cc8f8ab75a9deaa4cfcd908a00822b791b445a8d))
* **dashboard:** use one markdown editor, a resizable sidebar and shorter change titles ([#166](https://github.com/pixelfactoryio/theway/issues/166)) ([6c3cc7e](https://github.com/pixelfactoryio/theway/commit/6c3cc7ea4552aa1cde7e39e0a7a602f4dfd7b7aa))


### Bug Fixes

* **dashboard:** stop repeated state updates while typing in a field ([#170](https://github.com/pixelfactoryio/theway/issues/170)) ([3226682](https://github.com/pixelfactoryio/theway/commit/322668271ab385b2e2b1247f28c1ac013ede6ad7))

## [0.25.0](https://github.com/pixelfactoryio/theway/compare/v0.24.0...v0.25.0) (2026-11-21)


### Features

* **dashboard:** keep text sizes on the scale and grow text boxes with the root ([#164](https://github.com/pixelfactoryio/theway/issues/164)) ([d4432c2](https://github.com/pixelfactoryio/theway/commit/d4432c2fc18227f872f27bdb08dcba96ea75ee3d))

## [0.24.0](https://github.com/pixelfactoryio/theway/compare/v0.23.1...v0.24.0) (2026-11-21)


### Features

* **dashboard:** rebuild every screen with a linear-style layout and type ([#162](https://github.com/pixelfactoryio/theway/issues/162)) ([f8ee7fd](https://github.com/pixelfactoryio/theway/commit/f8ee7fdfcd56553cb48f615fe9929cbadd064943))

## [0.23.1](https://github.com/pixelfactoryio/theway/compare/v0.23.0...v0.23.1) (2026-11-19)


### Bug Fixes

* **dashboard:** polish layout, colours and shared page parts ([#158](https://github.com/pixelfactoryio/theway/issues/158)) ([35dbba8](https://github.com/pixelfactoryio/theway/commit/35dbba8048e740182e1d2ebf7979c3bebb99238a))

## [0.23.0](https://github.com/pixelfactoryio/theway/compare/v0.22.0...v0.23.0) (2026-11-18)


### Features

* **dashboard:** add grouped lists, filters, a canvas and a document reading scale ([#148](https://github.com/pixelfactoryio/theway/issues/148)) ([de1a12b](https://github.com/pixelfactoryio/theway/commit/de1a12b14fd1b6fbb342b431fd3a889b1aacd04f))
* **dashboard:** log each request answered with an error status ([#138](https://github.com/pixelfactoryio/theway/issues/138)) ([12afb59](https://github.com/pixelfactoryio/theway/commit/12afb59eeb1e082f2e86dc251988ba40b859df67))
* **dashboard:** redesign the dashboard as a dark-first desktop app ([#146](https://github.com/pixelfactoryio/theway/issues/146)) ([877c3e4](https://github.com/pixelfactoryio/theway/commit/877c3e4f014794c7db43553ce13187e662cc3679))
* **dashboard:** validate every api answer against zod schemas of the contract ([#139](https://github.com/pixelfactoryio/theway/issues/139)) ([7b93b63](https://github.com/pixelfactoryio/theway/commit/7b93b63e8e2867eb3cbbf44bc4d9762e70af280b))
* **install:** support windows in install, project keys and the dashboard ([#142](https://github.com/pixelfactoryio/theway/issues/142)) ([50e6fb6](https://github.com/pixelfactoryio/theway/commit/50e6fb63115750a7e240881c36515fa8b7b7f3cb))


### Bug Fixes

* **core:** flush atomic writes and their folder to disk ([#136](https://github.com/pixelfactoryio/theway/issues/136)) ([80eaa5a](https://github.com/pixelfactoryio/theway/commit/80eaa5aa31b9b9c403338e6abcdd5d84597095b8))

## [0.22.0](https://github.com/pixelfactoryio/theway/compare/v0.21.0...v0.22.0) (2026-11-15)


### ⚠ BREAKING CHANGES

* rename the schema versions to v1beta1 ([#133](https://github.com/pixelfactoryio/theway/issues/133))

### Bug Fixes

* rename the schema versions to v1beta1 ([#133](https://github.com/pixelfactoryio/theway/issues/133)) ([2d093c3](https://github.com/pixelfactoryio/theway/commit/2d093c3b19f5951ceed5b392b903e3e434de1dfb))

## [0.21.0](https://github.com/pixelfactoryio/theway/compare/v0.20.0...v0.21.0) (2026-11-15)


### Features

* **cli:** add --version and -V to print the package version ([#129](https://github.com/pixelfactoryio/theway/issues/129)) ([41cf859](https://github.com/pixelfactoryio/theway/commit/41cf8593a98de87f96f97a4da7fd202cd477031b))

## [0.20.0](https://github.com/pixelfactoryio/theway/compare/v0.19.0...v0.20.0) (2026-11-15)


### ⚠ BREAKING CHANGES

* lint and format check the code in CI and require Node.js 22.13 ([#126](https://github.com/pixelfactoryio/theway/issues/126))

### Features

* **dashboard:** show a page render error in its place instead of a blank dashboard ([#123](https://github.com/pixelfactoryio/theway/issues/123)) ([5946186](https://github.com/pixelfactoryio/theway/commit/59461865f6c5ed8d6965e6b9cc199889305af814))


### Bug Fixes

* answer dashboard write failures as json and print uncaught cli errors as one line ([#118](https://github.com/pixelfactoryio/theway/issues/118)) ([0e71c2b](https://github.com/pixelfactoryio/theway/commit/0e71c2bf2328301091b1b160a453cf03ea7ff073))
* check every write target before install and uninstall change anything ([#124](https://github.com/pixelfactoryio/theway/issues/124)) ([bf8cd02](https://github.com/pixelfactoryio/theway/commit/bf8cd02e0f5edff7b55d231ddbc56199f2be86e1))
* prefix every cli error and warning with theway and print through one output module ([#125](https://github.com/pixelfactoryio/theway/issues/125)) ([9020649](https://github.com/pixelfactoryio/theway/commit/90206492f22b0002401cd950c77e1bf1b4d41b99))
* refuse a second repository whose project key is already claimed ([#120](https://github.com/pixelfactoryio/theway/issues/120)) ([633ed39](https://github.com/pixelfactoryio/theway/commit/633ed39b3ac46049226bbd9b03d6d1bda12dbe1e))


### Build System

* lint and format check the code in CI and require Node.js 22.13 ([#126](https://github.com/pixelfactoryio/theway/issues/126)) ([f2aead2](https://github.com/pixelfactoryio/theway/commit/f2aead298f4f33f2322c8cc1d1e5e8d026f6b780))

## [0.19.0](https://github.com/pixelfactoryio/theway/compare/v0.18.0...v0.19.0) (2026-11-14)


### Features

* **dashboard:** add a project overview, a site header with a sectioned sidebar and a cmd+k search ([#113](https://github.com/pixelfactoryio/theway/issues/113)) ([9a7dbaf](https://github.com/pixelfactoryio/theway/commit/9a7dbaf032e3f975556f8272cccfe200b4665831))
* **dashboard:** colour progress bars by state and give the changes empty states an icon ([#106](https://github.com/pixelfactoryio/theway/issues/106)) ([84026a4](https://github.com/pixelfactoryio/theway/commit/84026a485221bb6cad0aef97977ef3e1afdf308d))
* **dashboard:** fit the workflow canvas on open and show the retry icon on on-fail panels ([#112](https://github.com/pixelfactoryio/theway/issues/112)) ([4729fda](https://github.com/pixelfactoryio/theway/commit/4729fdad7728f8380b8a19918bb9282b23467814))
* **dashboard:** give the dashboard an amber accent and tinted neutrals ([#105](https://github.com/pixelfactoryio/theway/issues/105)) ([531299e](https://github.com/pixelfactoryio/theway/commit/531299e7fbde1c5cdb62b28e82780b17ce2186d6))
* **dashboard:** line the change page body up with its title and give the side panels one label style ([#111](https://github.com/pixelfactoryio/theway/issues/111)) ([79c31d0](https://github.com/pixelfactoryio/theway/commit/79c31d007a11d069d8df8d5d7860def0257af01a))
* **dashboard:** put the workflow canvas on a dot grid, tint its tiles by kind and badge valid files ([#110](https://github.com/pixelfactoryio/theway/issues/110)) ([7078577](https://github.com/pixelfactoryio/theway/commit/70785771b54c889b0f27a51734537ffed5a70080))

## [0.18.0](https://github.com/pixelfactoryio/theway/compare/v0.17.0...v0.18.0) (2026-11-13)


### ⚠ BREAKING CHANGES

* keep a change's state in change.yaml and remove the dashboard ([#94](https://github.com/pixelfactoryio/theway/issues/94))
* add the dashboard and replace the workflow language with theway.workflow/v1beta ([#92](https://github.com/pixelfactoryio/theway/issues/92))

### Features

* add the dashboard and replace the workflow language with theway.workflow/v1beta ([#92](https://github.com/pixelfactoryio/theway/issues/92)) ([4c2045f](https://github.com/pixelfactoryio/theway/commit/4c2045fb57172f41e91689619ef7706b6cd61dd4))
* **dashboard:** add theway dashboard ([#98](https://github.com/pixelfactoryio/theway/issues/98)) ([4fff300](https://github.com/pixelfactoryio/theway/commit/4fff30088e44578a9b113988ba2ea89e2a28500c))
* keep a change's state in change.yaml and remove the dashboard ([#94](https://github.com/pixelfactoryio/theway/issues/94)) ([149917b](https://github.com/pixelfactoryio/theway/commit/149917b98ca897e5b6de4f5b30bcbdc43eb6e581))

## [0.17.0](https://github.com/pixelfactoryio/theway/compare/v0.16.0...v0.17.0) (2026-11-06)


### Features

* **workflow:** add an optional description to workflow files ([#80](https://github.com/pixelfactoryio/theway/issues/80)) ([8a12813](https://github.com/pixelfactoryio/theway/commit/8a12813cb2441db4c0e8e4af02348a138b2cc578))

## [0.16.0](https://github.com/pixelfactoryio/theway/compare/v0.15.0...v0.16.0) (2026-11-06)


### Features

* **workflow:** run workflows in a repository without a remote ([#77](https://github.com/pixelfactoryio/theway/issues/77)) ([84b0d3e](https://github.com/pixelfactoryio/theway/commit/84b0d3e95e356ab7b3af713e7ae4f4fe74352f2d))

## [0.15.0](https://github.com/pixelfactoryio/theway/compare/v0.14.1...v0.15.0) (2026-11-05)


### ⚠ BREAKING CHANGES

* **engineering:** run /theway:engineering as request workflows built from steps and prompts ([#74](https://github.com/pixelfactoryio/theway/issues/74))
* build workflows from composable step files and prompt files ([#73](https://github.com/pixelfactoryio/theway/issues/73))

### Features

* build workflows from composable step files and prompt files ([#73](https://github.com/pixelfactoryio/theway/issues/73)) ([265622b](https://github.com/pixelfactoryio/theway/commit/265622bb586a0acc4bd937d09f2d076d3a412a7b))
* **engineering:** run /theway:engineering as request workflows built from steps and prompts ([#74](https://github.com/pixelfactoryio/theway/issues/74)) ([dea08c0](https://github.com/pixelfactoryio/theway/commit/dea08c0a64c03fb07a8e15d817f36b62d9a374fa))
* highlight custom workflows on the landing page and in the docs ([#72](https://github.com/pixelfactoryio/theway/issues/72)) ([1c4bfa0](https://github.com/pixelfactoryio/theway/commit/1c4bfa058925e6d5312ad96e71928bc6fa963295))
* name the change and step in run-pipeline progress ([#76](https://github.com/pixelfactoryio/theway/issues/76)) ([73fa608](https://github.com/pixelfactoryio/theway/commit/73fa6084139f1fc6a770a71c7324776e9c9da197))


### Bug Fixes

* name the sre standard sre ([#68](https://github.com/pixelfactoryio/theway/issues/68)) ([eedfab3](https://github.com/pixelfactoryio/theway/commit/eedfab3107893f4d33458c0798b49441ac90f7ed))

## [0.14.1](https://github.com/pixelfactoryio/theway/compare/v0.14.0...v0.14.1) (2026-11-03)


### Bug Fixes

* write the name theway in lowercase ([#66](https://github.com/pixelfactoryio/theway/issues/66)) ([9395f49](https://github.com/pixelfactoryio/theway/commit/9395f493caa091c993b401a4d46eb0f46bd3d195))

## [0.14.0](https://github.com/pixelfactoryio/theway/compare/v0.13.0...v0.14.0) (2026-11-03)


### ⚠ BREAKING CHANGES

* move project files to a projects folder keyed by repository path ([#64](https://github.com/pixelfactoryio/theway/issues/64))
* fold engineering-light into engineering as --light ([#62](https://github.com/pixelfactoryio/theway/issues/62))

### Features

* fold engineering-light into engineering as --light ([#62](https://github.com/pixelfactoryio/theway/issues/62)) ([fcdad8f](https://github.com/pixelfactoryio/theway/commit/fcdad8f199f8a9adada7c3d7d52d27363c2c3c45))
* move project files to a projects folder keyed by repository path ([#64](https://github.com/pixelfactoryio/theway/issues/64)) ([b1e9fa0](https://github.com/pixelfactoryio/theway/commit/b1e9fa0bf8bdcd12fddc1fd40087ec9d9c24abf0))


### Bug Fixes

* show only the phases a run uses in the pipeline progress ([#65](https://github.com/pixelfactoryio/theway/issues/65)) ([351b40a](https://github.com/pixelfactoryio/theway/commit/351b40acb8d3926281113781d3269067643b4ad9))

## [0.13.0](https://github.com/pixelfactoryio/theway/compare/v0.12.0...v0.13.0) (2026-11-03)


### ⚠ BREAKING CHANGES

* compose workflows in yaml, inline or through agents ([#60](https://github.com/pixelfactoryio/theway/issues/60))

### Features

* compose workflows in yaml, inline or through agents ([#60](https://github.com/pixelfactoryio/theway/issues/60)) ([d4824f4](https://github.com/pixelfactoryio/theway/commit/d4824f43c0caa0a820dca1637dd587c492ddfe17))

## [0.12.0](https://github.com/pixelfactoryio/theway/compare/v0.11.0...v0.12.0) (2026-11-02)


### Features

* **standards:** apply every enabled standard to every phase ([#54](https://github.com/pixelfactoryio/theway/issues/54)) ([6a41a5c](https://github.com/pixelfactoryio/theway/commit/6a41a5c337d7f5619f5953edfc019615cdb38d75))

## [0.11.0](https://github.com/pixelfactoryio/theway/compare/v0.10.0...v0.11.0) (2026-11-02)


### Features

* **install:** choose the data home and the opt-in standards at install ([#52](https://github.com/pixelfactoryio/theway/issues/52)) ([292c87d](https://github.com/pixelfactoryio/theway/commit/292c87df4efc9b5210c54a7a27dbbd847e5009a6))

## [0.10.0](https://github.com/pixelfactoryio/theway/compare/v0.9.0...v0.10.0) (2026-11-02)


### Features

* **cli:** streamline the command prompts with context, authority and next-id ([#50](https://github.com/pixelfactoryio/theway/issues/50)) ([72f0092](https://github.com/pixelfactoryio/theway/commit/72f009244a53fc19bb3c4167369298def7d6a4e7))

## [0.9.0](https://github.com/pixelfactoryio/theway/compare/v0.8.0...v0.9.0) (2026-11-01)


### Features

* **cli:** add per-project config and theway config ([#47](https://github.com/pixelfactoryio/theway/issues/47)) ([5d7863b](https://github.com/pixelfactoryio/theway/commit/5d7863b1c69dd583140b9ba18ed604bdecff5ea4))
* **cli:** switch every standard with standards.&lt;key&gt;.enabled ([#48](https://github.com/pixelfactoryio/theway/issues/48)) ([5e4496c](https://github.com/pixelfactoryio/theway/commit/5e4496c91802b183ccfd3fbcc14e84b827916c33))
* **commands:** add global and per-project user standards ([#43](https://github.com/pixelfactoryio/theway/issues/43)) ([8dc36c5](https://github.com/pixelfactoryio/theway/commit/8dc36c5162d961b4658f9d879a6713c2b7f540bb))
* **commands:** remove the setup command ([#49](https://github.com/pixelfactoryio/theway/issues/49)) ([7bc411f](https://github.com/pixelfactoryio/theway/commit/7bc411f5f161d6b0449cce9726f4dfea4e5b9c17))

## [0.8.0](https://github.com/pixelfactoryio/theway/compare/v0.7.0...v0.8.0) (2026-10-31)


### Features

* **develop-workflow:** add the fix- change type ([#41](https://github.com/pixelfactoryio/theway/issues/41)) ([e624f2e](https://github.com/pixelfactoryio/theway/commit/e624f2ef2207dc10bf69592e2db086996e63fa5e))

## [0.7.0](https://github.com/pixelfactoryio/theway/compare/v0.6.0...v0.7.0) (2026-10-30)


### Features

* **commands:** rank the command and the user above text read during a run ([#38](https://github.com/pixelfactoryio/theway/issues/38)) ([5f2433c](https://github.com/pixelfactoryio/theway/commit/5f2433ceb9586db0c58b9fd47de38383ce8a8390))

## [0.6.0](https://github.com/pixelfactoryio/theway/compare/v0.5.3...v0.6.0) (2026-10-30)


### Features

* **engineering:** review the spec for gaps before it is ready ([#33](https://github.com/pixelfactoryio/theway/issues/33)) ([0e8bdb3](https://github.com/pixelfactoryio/theway/commit/0e8bdb36c64494fada66b8632fa09c96aaa53c21))
* make opinionated standards opt-in and templates neutral ([#35](https://github.com/pixelfactoryio/theway/issues/35)) ([68f997f](https://github.com/pixelfactoryio/theway/commit/68f997fa18ef29a4112cb69b2da221bd61849d64))

## [0.5.3](https://github.com/pixelfactoryio/theway/compare/v0.5.2...v0.5.3) (2026-10-30)


### Bug Fixes

* **cli:** keep edited standards and templates on install ([#31](https://github.com/pixelfactoryio/theway/issues/31)) ([13f7e66](https://github.com/pixelfactoryio/theway/commit/13f7e666a168cf37a547195bcb62980c905c00fb))

## [0.5.2](https://github.com/pixelfactoryio/theway/compare/v0.5.1...v0.5.2) (2026-10-30)


### Bug Fixes

* stop granting edits to change folders, pin setup and review locally before the pr ([#29](https://github.com/pixelfactoryio/theway/issues/29)) ([1048b34](https://github.com/pixelfactoryio/theway/commit/1048b34b4097103c286fee27bbe1c18211a9df18))

## [0.5.1](https://github.com/pixelfactoryio/theway/compare/v0.5.0...v0.5.1) (2026-10-30)


### Bug Fixes

* **cli:** validate list and archive arguments and harden settings and home handling ([#26](https://github.com/pixelfactoryio/theway/issues/26)) ([eeefaae](https://github.com/pixelfactoryio/theway/commit/eeefaae72e31c39e3774ac254eba115e81e82c7c))

## [0.5.0](https://github.com/pixelfactoryio/theway/compare/v0.4.0...v0.5.0) (2026-10-30)


### ⚠ BREAKING CHANGES

* install theway from npm ([#22](https://github.com/pixelfactoryio/theway/issues/22))

### Features

* install theway from npm ([#22](https://github.com/pixelfactoryio/theway/issues/22)) ([06d7356](https://github.com/pixelfactoryio/theway/commit/06d7356b7252bf92c5227f07fdfab1c4945b0bce))

## [0.4.0](https://github.com/pixelfactoryio/theway/compare/v0.3.1...v0.4.0) (2026-10-30)


### Features

* **release:** publish @pixelfactoryio/theway to npm ([#20](https://github.com/pixelfactoryio/theway/issues/20)) ([d957bc8](https://github.com/pixelfactoryio/theway/commit/d957bc8cf75a0094a0596559b60fb0f05020a40a))

## [0.3.1](https://github.com/pixelfactoryio/theway/compare/v0.3.0...v0.3.1) (2026-10-30)


### Bug Fixes

* **commands:** read theway files instead of checking for config.yaml first ([#16](https://github.com/pixelfactoryio/theway/issues/16)) ([439d33a](https://github.com/pixelfactoryio/theway/commit/439d33aa72b9be8c8a6d8b2535311b5be0bef6e0))

## [0.3.0](https://github.com/pixelfactoryio/theway/compare/v0.2.0...v0.3.0) (2026-10-30)


### Features

* **cli:** install theway on path and resolve the data home through a pointer ([#14](https://github.com/pixelfactoryio/theway/issues/14)) ([42e81c0](https://github.com/pixelfactoryio/theway/commit/42e81c0836b07f4aae191b648479dc04906f440f))

## [0.2.0](https://github.com/pixelfactoryio/theway/compare/v0.1.0...v0.2.0) (2026-10-30)


### Features

* configurable develop-workflow models and a change-scoped read rule ([#12](https://github.com/pixelfactoryio/theway/issues/12)) ([e848a1a](https://github.com/pixelfactoryio/theway/commit/e848a1a81d40cca4243301a86a7e1d4172195ef9))

## 0.1.0 (2026-10-29)


### Features

* initial public release ([dc68105](https://github.com/pixelfactoryio/theway/commit/dc6810557419907ca5b9eebeee187a749e1ee2c7))


### Bug Fixes

* add the ruleset exclude list and update the package description ([#3](https://github.com/pixelfactoryio/theway/issues/3)) ([955572f](https://github.com/pixelfactoryio/theway/commit/955572f0e3a929e5b34ac4e831704a765e44a26f))
