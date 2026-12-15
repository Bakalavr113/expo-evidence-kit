require 'xcodeproj'
dir = File.expand_path('../../rust/target/review', __dir__)
project = Xcodeproj::Project.new(File.join(dir, 'Demo.xcodeproj'))
target = project.new_target(:ui_test_bundle, 'Demo', :ios, '17.0')
target.build_configurations.each do |config|
  config.build_settings.merge!('PRODUCT_BUNDLE_IDENTIFIER' => 'dev.evidencekit.uitests',
    'SWIFT_VERSION' => '5.0', 'GENERATE_INFOPLIST_FILE' => 'YES')
end
target.source_build_phase.add_file_reference(project.main_group.new_file(File.join(__dir__, 'Demo.swift')))
project.save
scheme = Xcodeproj::XCScheme.new
scheme.add_build_target(target, false)
scheme.add_test_target(target)
scheme.save_as(project.path, 'Demo', true)
