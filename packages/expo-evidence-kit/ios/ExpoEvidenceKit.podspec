require 'json'

package = JSON.parse(File.read(File.join(__dir__, '..', 'package.json')))

Pod::Spec.new do |s|
  s.name           = 'ExpoEvidenceKit'
  s.version        = package['version']
  s.summary        = package['description']
  s.description    = package['description']
  s.license        = package['license']
  s.author         = package['author']
  s.homepage       = package['homepage']
  s.platforms      = {
    :ios => '16.4'
  }
  s.swift_version  = '5.9'
  s.source         = { git: '' }
  s.static_framework = true

  s.dependency 'ExpoModulesCore'

  # Opt in with the config plugin: ["expo-evidence-kit", { "reranker": true }].
  properties = File.join(Pod::Config.instance.installation_root, 'Podfile.properties.json')
  if File.exist?(properties) && JSON.parse(File.read(properties))['evidencekit.reranker'] == 'true'
    s.dependency 'onnxruntime-objc', '1.30.0'
  end

  # Swift/Objective-C compatibility
  s.pod_target_xcconfig = {
    'DEFINES_MODULE' => 'YES',
  }

  s.source_files = "*.swift", "Generated/*.{swift,h}"
  s.vendored_frameworks = "Generated/EvidenceCore.xcframework"
end
