# frozen_string_literal: true

require "json"
require "open3"
require "yaml"

NEEDS_FORM = "Needs Form"
COMMENT_MARKER = "<!-- baas-issue-intake -->"

def api(path, method: nil, data: nil, pages: false)
  args = ["gh", "api", path]
  args += ["--method", method] if method
  args += ["--input", "-"] if data
  args += ["--paginate", "--slurp"] if pages
  output, status = Open3.capture2(*args, stdin_data: data ? JSON.generate(data) : "")
  abort "GitHub API request failed (#{method || 'GET'} #{path})." unless status.success?
  JSON.parse(output) unless output.strip.empty?
end

# Only form headings delimit answers. Other Markdown headings belong to the author.
def answers_by_heading(body, headings)
  answers = {}
  current = nil
  fence = nil
  body.gsub(/<!--.*?(?:-->|\z)/m, "").each_line do |line|
    line = line.chomp
    if fence
      closing = line.match(/\A {0,3}(`{3,}|~{3,})[ \t]*\z/)
      if closing && closing[1].start_with?(fence)
        fence = nil
        next
      end
    elsif (opening = line.match(/\A {0,3}(`{3,}|~{3,})/))
      fence = opening[1]
      next
    elsif line.start_with?("### ") && headings.include?(line[4..].rstrip)
      current = line[4..].rstrip
      answers[current] = []
      next
    end
    answers[current] << line if current
  end
  answers.transform_values { |lines| lines.join("\n").gsub(/\A[[:space:]]+|[[:space:]]+\z/, "") }
end

def labels_for(body, forms)
  fields = forms.flat_map { |form| form.fetch("body") }.reject { |field| field["type"] == "markdown" }
  headings = fields.map { |field| field.fetch("attributes").fetch("label") }
  answers = answers_by_heading(body, headings)
  forms.each do |form|
    labels = form.fetch("labels").dup
    valid = form.fetch("body").all? do |field|
      next true if field["type"] == "markdown"
      attrs = field.fetch("attributes")
      answer = answers[attrs.fetch("label")]
      if answer.nil? || answer.empty? || answer == "_No response_"
        next !field.dig("validations", "required")
      end
      if field["type"] == "dropdown"
        next false unless attrs.fetch("options").include?(answer)
        labels << answer if field["id"] == "area" && answer != "Other / Unsure"
      end
      true
    end
    return labels if valid
  end
  nil
end

def leave_form_help(path, chooser_url)
  comments = api("#{path}/comments", pages: true).flatten
  return if comments.any? { |c| c.dig("user", "login") == "github-actions[bot]" && c["body"].to_s.include?(COMMENT_MARKER) }

  message = <<~MARKDOWN
    #{COMMENT_MARKER}
    请从[模板列表](#{chooser_url})选择合适的表单，按表单标题补全本 Issue 正文中的必填项，并使用下拉框中列出的选项。保存后会自动复核，通过后将重新打开。

    Choose an [issue form](#{chooser_url}), edit this issue's description using its field headings, and complete every required field. Use the listed values for dropdowns. The issue will reopen automatically once the description passes validation.
  MARKDOWN
  api("#{path}/comments", method: "POST", data: { body: message })
end

def process_issue
  event = JSON.parse(File.read(ENV.fetch("GITHUB_EVENT_PATH")))
  repo = ENV.fetch("GITHUB_REPOSITORY")
  path = "repos/#{repo}/issues/#{Integer(event.fetch('issue').fetch('number'))}"
  forms = Dir[".github/ISSUE_TEMPLATE/[1-4]*.yml"].sort.map { |file| YAML.safe_load(File.read(file)) }
  abort "No issue forms found." if forms.empty?

  loop do
    issue = api(path)
    labels = issue.fetch("labels").map { |label| label.fetch("name") }
    flagged = labels.include?(NEEDS_FORM)
    return unless flagged || (event.fetch("action") == "opened" && issue["state"] == "open")
    return if issue.dig("user", "type") == "Bot" && issue.dig("user", "login") == "renovate[bot]" && issue["title"] == "Dependency Dashboard"

    selected = labels_for(issue["body"].to_s, forms)
    if selected
      missing = selected - labels
      api("#{path}/labels", method: "POST", data: { labels: missing }) unless missing.empty?
      if flagged
        api(path, method: "PATCH", data: { state: "open" }) if issue["state"] == "closed"
        api("#{path}/labels/Needs%20Form", method: "DELETE")
      end
    else
      api("#{path}/labels", method: "POST", data: { labels: [NEEDS_FORM] }) unless flagged
      chooser = "#{ENV.fetch('GITHUB_SERVER_URL', 'https://github.com')}/#{repo}/issues/new/choose"
      leave_form_help(path, chooser)
      # An edit before the label was added may not have queued another job.
      latest = api(path)
      next if latest["body"] != issue["body"]
      if latest["state"] == "open" && latest.fetch("labels").any? { |label| label["name"] == NEEDS_FORM }
        api(path, method: "PATCH", data: { state: "closed", state_reason: "not_planned" })
      end
    end
    return
  end
end

process_issue if $PROGRAM_NAME == __FILE__
