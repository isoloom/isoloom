# The machines' start order. Vagrant brings a command's machines up at once when their provider
# can (libvirt), one after the other in the Vagrantfile's order otherwise; Isoloom asks for the
# latter everywhere but on libvirt (VAGRANT_NO_PARALLEL), the order being the one each machine
# starts after (IsoloomBoot::AFTER, set after this file: its `depends_on`, its network's gateway,
# its volumes' owner, Isoloom's router, and for the controller every other machine). On libvirt,
# a machine's `vagrant up` waits for those of them the same command brings up, so they still
# come first; one that failed stops the machines waiting for it.
module IsoloomBoot
  # The provider this command asks for: `--provider <p>` or `--provider=<p>`, else Vagrant's
  # default (VAGRANT_DEFAULT_PROVIDER); nil when neither says.
  def self.provider(argv = ARGV, env = ENV)
    argv.each_with_index do |arg, i|
      return argv[i + 1] if arg == "--provider"
      return arg.delete_prefix("--provider=") if arg.start_with?("--provider=")
    end
    env["VAGRANT_DEFAULT_PROVIDER"]
  end

  # The machines a `vagrant up` (`argv`) brings up: the ones it names, a `/regexp/` as Vagrant
  # reads one, else every machine `vagrant up` starts (ON_DEMAND's are left out).
  def self.batch(argv = ARGV)
    named = []
    valued = false
    argv.drop_while { |arg| arg != "up" }.drop(1).each do |arg|
      if valued
        valued = false
      elsif %w[--provider --provision-with].include?(arg)
        valued = true
      elsif !arg.start_with?("-")
        named << arg
      end
    end
    return AFTER.keys - ON_DEMAND if named.empty?
    AFTER.keys.select do |machine|
      named.any? do |n|
        n.length > 2 && n.start_with?("/") && n.end_with?("/") ? machine.match?(Regexp.new(n[1..-2])) : machine == n
      end
    end
  end

  # Why `machine` wasn't started: `other`, which it starts after, failed.
  class Failed < (defined?(Vagrant::Errors::VagrantError) ? Vagrant::Errors::VagrantError : StandardError)
    def initialize(machine, other)
      @text = "#{machine} starts after #{other}, whose `vagrant up` failed: #{machine} wasn't started"
      super()
    end

    def error_message
      @text
    end

    def message
      @text
    end
  end

  @lock = Mutex.new
  @changed = ConditionVariable.new
  @ended = {}

  # The machines `machine` starts after, among those `batch` brings up.
  def self.waited(machine, batch = self.batch)
    AFTER.fetch(machine, []) & batch
  end

  # Waits until each of `others` has ended its `vagrant up`; raises Failed naming the first that
  # failed.
  def self.wait(machine, others)
    @lock.synchronize do
      others.each do |other|
        @changed.wait(@lock) until @ended.key?(other)
        raise Failed.new(machine, other) unless @ended[other]
      end
    end
  end

  # Records that `machine`'s `vagrant up` ended, `ok` or not, and wakes the machines waiting.
  def self.ended(machine, ok)
    @lock.synchronize do
      @ended[machine] = ok
      @changed.broadcast
    end
  end
end

ENV["VAGRANT_NO_PARALLEL"] = "1" unless IsoloomBoot.provider == "libvirt"

if defined?(Vagrant) && Vagrant.respond_to?(:plugin)
  module IsoloomBoot
    # First in a machine's `up`: waits for the machines it starts after when machines come up
    # at once, then records how its `up` ended, even when it failed.
    class Wait
      def initialize(app, _env)
        @app = app
      end

      def call(env)
        machine = env[:machine].name.to_s
        ok = false
        begin
          unless ENV["VAGRANT_NO_PARALLEL"]
            others = IsoloomBoot.waited(machine)
            unless others.empty?
              env[:ui].info("Waiting for #{others.join(", ")} to be up first")
              IsoloomBoot.wait(machine, others)
              env[:ui].info("#{others.join(", ")} up: starting")
            end
          end
          @app.call(env)
          ok = true
        ensure
          IsoloomBoot.ended(machine, ok)
        end
      end
    end

    class Plugin < Vagrant.plugin("2")
      name "isoloom start order"
      action_hook(:isoloom_start_order, :machine_action_up) { |hook| hook.prepend(Wait) }
    end
  end
end
